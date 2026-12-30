//! What a build that is followed has found so far.

use crate::Model;
use ploceus_kernel::times;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Kept {
    pub model: Model,
    /// The build itself is over: what runs now are trials of its fixes.
    pub whole: bool,
    pub at: Instant,
    pub took: Duration,
}

pub static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// Lines a long command (a sweep) has found so far.
pub static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A check answered after the build: known from here on, whatever stops the ones after it.
pub fn answered(text: &str, r: &crate::CheckReport) {
    if !times::followed() || ploceus_kernel::par::is_spare() {
        return;
    }
    if let Some(k) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        && let Some(c) = k.model.checks.iter_mut().find(|c| c.text == text && c.detail == crate::simulated::DEFERRED)
    {
        *c = r.clone();
    }
}

/// A line a long command found, told if it does not get to its end.
pub fn said(line: &str) {
    if times::followed() {
        SAID.lock().unwrap_or_else(|e| e.into_inner()).push(line.to_string());
    }
}
