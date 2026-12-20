//! Modelled threads, built once and copied.
//!
//! A helical thread is the slowest primitive (a fitted helix swept and joined to its core,
//! hundreds of milliseconds to seconds), and the same one comes back again and again: every
//! rebuild of a design after an edit, each variant built beside it, each step of a parameter
//! sweep, and a nut and bolt of one size in one design. The solid depends only on its size,
//! pitch, lengths, tolerance and placement, so it is kept by those (their exact bits) and
//! copied, with its faces renamed to the feature asking for it.

use crate::KernelError;
use crate::topo::Body;
use panda_geom::Frame;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

type Key = [u64; 19];

/// Threads kept at most (each a few hundred kilobytes); the table starts over past this.
const MAX: usize = 32;

static TABLE: LazyLock<Mutex<HashMap<Key, (String, Body)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn key(axis: &Frame, d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64) -> Key {
    let v = [
        axis.origin.x, axis.origin.y, axis.origin.z, axis.x.x, axis.x.y, axis.x.z, axis.y.x, axis.y.y, axis.y.z, axis.z.x, axis.z.y, axis.z.z, d, pitch, core.0, core.1, ridge.0, ridge.1, tol,
    ];
    v.map(f64::to_bits)
}

/// The body with every name of `from` changed to `to`.
fn renamed(mut b: Body, from: &str, to: &str) -> Body {
    if from != to {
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

/// How many threads were modelled (not copied) so far in this process.
static BUILT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[allow(clippy::too_many_arguments)]
pub(crate) fn get_or_build(axis: &Frame, d: f64, pitch: f64, core: (f64, f64), ridge: (f64, f64), tol: f64, feature: &str, build: impl FnOnce() -> Result<Body, KernelError>) -> Result<Body, KernelError> {
    let k = key(axis, d, pitch, core, ridge, tol);
    if let Some((name, b)) = TABLE.lock().unwrap().get(&k) {
        return Ok(renamed(b.clone(), name, feature));
    }
    let b = build()?;
    BUILT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // A build the time budget cut into is not kept (a march in it may have stopped short).
    if crate::budget::spent() {
        return Ok(b);
    }
    let mut t = TABLE.lock().unwrap();
    if t.len() >= MAX {
        t.clear();
    }
    t.insert(k, (feature.to_string(), b.clone()));
    Ok(b)
}

/// Threads modelled (rather than copied) so far in this process.
pub fn threads_built() -> usize {
    BUILT.load(std::sync::atomic::Ordering::Relaxed)
}
