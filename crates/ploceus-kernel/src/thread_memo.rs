//! Modelled threads, built once per size and placed as copies.
//!
//! A helical thread is the slowest primitive (a fitted helix swept and joined to its core,
//! hundreds of milliseconds to seconds), and the same one comes back again and again: a
//! pattern of studs, a nut and bolt of one size, every rebuild of a design after an edit,
//! each variant built beside it, each step of a parameter sweep. The solid depends only on
//! its size, pitch, lengths and tolerance (their exact bits), given in its own axis frame;
//! where it stands is a rigid placement. So it is kept by those, and a later use anywhere
//! else is the kept solid moved rigidly from where it was built to the new axis (exact at
//! the same axis, a pure translation when only the origin differs), with its faces renamed
//! to the feature asking for it.

use crate::KernelError;
use crate::topo::Body;
use ploceus_geom::{Frame, Vec3};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

type Key = [u64; 7];

/// Threads kept at most (each a few hundred kilobytes); the table starts over past this.
const MAX: usize = 32;

/// Per size: the feature it was built for, the axis it was built on, and the solid.
static TABLE: LazyLock<Mutex<HashMap<Key, (String, Frame, Body)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn key(d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64) -> Key {
    [d, pitch, core.0, core.1, ridge.0, ridge.1, tol].map(f64::to_bits)
}

/// The body with every name of `from` changed to `to`.
fn renamed(mut b: Body, from: &str, to: &str) -> Body {
    if from != to {
        b.made.iter_mut().filter(|m| m.tag.feature == from).for_each(|m| m.tag.feature = to.to_string());
        for f in &mut b.faces {
            if f.tag.feature == from {
                f.tag.feature = to.to_string();
            }
            for m in &mut f.merged {
                if m.feature == from {
                    m.feature = to.to_string();
                }
            }
        }
    }
    b
}

/// The rigid motion taking geometry built on axis `from` to the same geometry on axis `to`
/// (as a frame: its coordinates are `from`'s world, its world is `to`'s world). `None` when
/// either frame is not orthonormal and right-handed (a copy would not be rigid).
fn motion(from: &Frame, to: &Frame) -> Option<Frame> {
    if from.orthonormality_error() > 1e-9 || to.orthonormality_error() > 1e-9 {
        return None;
    }
    if (from.x, from.y, from.z) == (to.x, to.y, to.z) {
        // Same directions: a translation, with the axes exact so points move by addition only.
        return Some(Frame { origin: to.origin - from.origin, x: Vec3::X, y: Vec3::Y, z: Vec3::Z });
    }
    // to ∘ from⁻¹: from⁻¹ has from's axes as rows and takes from.origin to zero.
    let rows = |a: Vec3, b: Vec3, c: Vec3| (Vec3 { x: a.x, y: b.x, z: c.x }, Vec3 { x: a.y, y: b.y, z: c.y }, Vec3 { x: a.z, y: b.z, z: c.z });
    let (ix, iy, iz) = rows(from.x, from.y, from.z);
    let inv = Frame { origin: -from.dir_to_local(from.origin), x: ix, y: iy, z: iz };
    let m = to.compose(&inv);
    (m.orthonormality_error() <= 1e-9).then_some(m)
}

/// How many threads were modelled (not copied) so far in this process.
static BUILT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The thread on `axis`: the kept one of this size moved there, or `build()` (then kept).
#[allow(clippy::too_many_arguments)]
pub(crate) fn get_or_build(axis: &Frame, d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64, feature: &str, build: impl FnOnce() -> Result<Body, KernelError>) -> Result<Body, KernelError> {
    let k = key(d, pitch, core, ridge, tol);
    // `pair_cache::cold`: as if nothing were kept (modelled, and not kept either).
    if crate::pair_cache::is_cold() {
        let b = build()?;
        BUILT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        *BUILT_BY_SIZE.lock().unwrap().entry(k).or_insert(0) += 1;
        return Ok(b);
    }
    let kept = TABLE.lock().unwrap().get(&k).cloned();
    if let Some((name, at, b)) = kept {
        if at == *axis {
            return Ok(renamed(b, &name, feature));
        }
        if let Some(m) = motion(&at, axis) {
            return Ok(renamed(b.placed(&m), &name, feature));
        }
    }
    // Which thread of a size is modelled and which are copies follows from the order of the
    // design's lines, and a copy differs from a modelled one in the last bits: work done early
    // (`par::offer`) is kept by its exact place, and counts once the build gets there.
    let at = (k, axis_bits(axis));
    if crate::par::is_spare() {
        if let Some((name, b)) = EARLY.lock().unwrap().get(&at) {
            return Ok(renamed(b.clone(), name, feature));
        }
        let b = build()?;
        if !crate::budget::spent() {
            let mut t = EARLY.lock().unwrap();
            if t.len() >= MAX {
                t.clear();
            }
            t.insert(at, (feature.to_string(), b.clone()));
        }
        return Ok(b);
    }
    let early = EARLY.lock().unwrap().remove(&at);
    let b = match early {
        Some((name, b)) => renamed(b, &name, feature),
        None => build()?,
    };
    BUILT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    *BUILT_BY_SIZE.lock().unwrap().entry(k).or_insert(0) += 1;
    // A build the time budget cut into is not kept (a march in it may have stopped short).
    if crate::budget::spent() {
        return Ok(b);
    }
    let mut t = TABLE.lock().unwrap();
    if t.len() >= MAX {
        t.clear();
    }
    t.insert(k, (feature.to_string(), *axis, b.clone()));
    Ok(b)
}

type Early = HashMap<(Key, [u64; 12]), (String, Body)>;
/// Threads modelled by spare work, by size and exact place.
static EARLY: LazyLock<Mutex<Early>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn axis_bits(f: &Frame) -> [u64; 12] {
    [f.origin.x, f.origin.y, f.origin.z, f.x.x, f.x.y, f.x.z, f.y.x, f.y.y, f.y.z, f.z.x, f.z.y, f.z.z].map(f64::to_bits)
}

/// Threads modelled (rather than copied) so far in this process.
pub fn threads_built() -> usize {
    BUILT.load(std::sync::atomic::Ordering::Relaxed)
}

static BUILT_BY_SIZE: LazyLock<Mutex<HashMap<Key, usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// How many times a thread of exactly this size was modelled (rather than copied) so far in
/// this process, wherever it stood.
pub fn times_built(d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64) -> usize {
    BUILT_BY_SIZE.lock().unwrap().get(&key(d, pitch, core, ridge, tol)).copied().unwrap_or(0)
}
