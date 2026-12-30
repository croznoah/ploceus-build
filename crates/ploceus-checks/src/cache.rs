//! The rebuild cache ([`ploceus_parts::cache`]), and whole designs kept in it.

pub use ploceus_parts::cache::*;

use crate::{CheckReport, Model};
use std::sync::{LazyLock, Mutex};

pub static MODELS: LazyLock<Mutex<Vec<(Key, Model)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Whole designs kept, most recent last (the agent and the app go back and forth between a
/// few versions).
pub const MAX_MODELS: usize = 8;

pub fn get_model(k: Key) -> Option<Model> {
    let m = MODELS.lock().ok()?;
    m.iter().rev().find(|(mk, _)| *mk == k).map(|(_, m)| m.clone())
}

pub fn put_model(k: Key, model: &Model) {
    // A line refused for running out of time is not remembered: the next build tries again.
    // (Nor is a check that did.)
    let late = |c: &CheckReport| c.pass.is_none() && (c.detail.contains("did not finish within its budget") || c.detail.contains("simulation budget was used"));
    // (Nor a design with checks not run: they may have been by then.)
    if crate::validate::timed_out() || model.checks.iter().any(|c| late(c) || c.waits()) {
        return;
    }
    if let Ok(mut m) = MODELS.lock() {
        m.retain(|(mk, _)| *mk != k);
        if m.len() >= MAX_MODELS {
            m.remove(0);
        }
        m.push((k, model.clone()));
    }
}
