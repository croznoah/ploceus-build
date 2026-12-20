//! The last version of each design that built with no errors, kept between builds so a build
//! that an edit broke can say which edit did it and the smallest change back that builds
//! (`panda_eval::recover`). Kept in `$PANDA_HISTORY_DIR`, else `$XDG_CACHE_HOME/panda/good`, else
//! `~/.cache/panda/good`, one file per design path. `PANDA_NO_HISTORY=1` turns it off.

use std::path::{Path, PathBuf};
use std::time::Duration;

fn dir() -> Option<PathBuf> {
    if std::env::var_os("PANDA_NO_HISTORY").is_some_and(|v| v != "0") {
        return None;
    }
    if let Some(d) = std::env::var_os("PANDA_HISTORY_DIR") {
        return Some(PathBuf::from(d));
    }
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(cache.join("panda").join("good"))
}

/// FNV-1a: stable across runs and Rust versions, unlike the standard hasher.
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn slot(design: &str) -> Option<PathBuf> {
    let full = std::fs::canonicalize(design).unwrap_or_else(|_| PathBuf::from(design));
    Some(dir()?.join(format!("{:016x}.panda", fnv(&full.to_string_lossy()))))
}

/// After a build of `design` (text `src`): remember it if it built cleanly; if it did not, say
/// what the edit since the last clean build broke, as a `recovery:` note on the model.
pub fn after_build(design: &str, src: &str, model: &mut panda_eval::Model) {
    let Some(path) = slot(design) else { return };
    if model.errors() == 0 {
        if model.parts.iter().any(|p| p.body.is_some()) {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(&path, src);
        }
        return;
    }
    let Ok(good) = std::fs::read_to_string(&path) else { return };
    let dir = Path::new(design).parent();
    if let Some(note) = panda_eval::recover(model, src, dir, &good, Duration::from_millis(2500)) {
        model.notes.push(note);
    }
}
