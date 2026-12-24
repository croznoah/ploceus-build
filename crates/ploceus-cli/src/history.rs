//! The last version of each design that built with no errors, kept between builds so a build
//! that an edit broke can say which edit did it and the smallest change back that builds
//! (`ploceus_eval::recover`). Kept in `$PLOCEUS_HISTORY_DIR`, else `$XDG_CACHE_HOME/ploceus/good`, else
//! `~/.cache/ploceus/good`, one file per design path. `PLOCEUS_NO_HISTORY=1` turns it off.

use std::path::{Path, PathBuf};
use std::time::Duration;

fn dir() -> Option<PathBuf> {
    // The crate's own tests build many designs at the same paths: keep them from reading or
    // writing the user's history (and their digests from depending on it).
    if cfg!(test) {
        return None;
    }
    if std::env::var_os("PLOCEUS_NO_HISTORY").is_some_and(|v| v != "0") {
        return None;
    }
    if let Some(d) = std::env::var_os("PLOCEUS_HISTORY_DIR") {
        return Some(PathBuf::from(d));
    }
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(cache.join("ploceus").join("good"))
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
    Some(slot_in(&dir()?, design))
}

fn slot_in(dir: &Path, design: &str) -> PathBuf {
    let full = std::fs::canonicalize(design).unwrap_or_else(|_| PathBuf::from(design));
    dir.join(format!("{:016x}.weave", fnv(&full.to_string_lossy())))
}

/// After a build of `design` (text `src`): remember it if it built cleanly; if it did not, say
/// what the edit since the last clean build broke, as a `recovery:` note on the model.
pub fn after_build(design: &str, src: &str, model: &mut ploceus_eval::Model) {
    let Some(path) = slot(design) else { return };
    after_build_at(&path, design, src, model);
}

fn after_build_at(path: &Path, design: &str, src: &str, model: &mut ploceus_eval::Model) {
    if model.errors() == 0 {
        if model.parts.iter().any(|p| p.body.is_some()) {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(path, src);
        }
        return;
    }
    let Ok(good) = std::fs::read_to_string(path) else { return };
    let dir = Path::new(design).parent();
    if let Some(note) = ploceus_eval::recover(model, src, dir, &good, Duration::from_millis(900)) {
        model.notes.push(note);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clean build is remembered; a later build an edit broke gets a `recovery:` note naming
    /// the edit; a build that was never clean says nothing.
    #[test]
    fn a_broken_build_is_compared_with_the_last_clean_one() {
        let dir = std::env::temp_dir().join(format!("ploceus-history-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let design = dir.join("d.weave");
        let design = design.to_string_lossy().to_string();
        let path = slot_in(&dir, &design);
        let good = "param r = 3\npart box material PLA {\n  body = box(40, 30, 10)\n  soft = fillet body.top.edges r\n}\n";
        let bad = good.replace("r = 3", "r = 30");
        // Never clean: nothing to compare with.
        let mut m = ploceus_eval::evaluate(&bad);
        after_build_at(&path, &design, &bad, &mut m);
        assert!(!m.notes.iter().any(|n| n.starts_with("recovery:")));
        let mut m = ploceus_eval::evaluate(good);
        after_build_at(&path, &design, good, &mut m);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), good);
        let mut m = ploceus_eval::evaluate(&bad);
        after_build_at(&path, &design, &bad, &mut m);
        let note = m.notes.iter().find(|n| n.starts_with("recovery:")).expect("a recovery note");
        assert!(note.contains("`r` went from 3 to 30"), "{note}");
        // The broken version is not remembered as good.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), good);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
