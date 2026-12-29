//! Settings › General › Reset: Ploceus as it was before it was first opened. A second Ploceus is
//! started, which waits for this one to be gone (so that nothing is written back), deletes what
//! was kept, and opens. Designs (saved or not), and the chats kept beside them, are not Ploceus's to delete.

use std::io::Read as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// What the second one is started with.
pub const FRESH: &str = "--fresh";

/// The folders Ploceus keeps things in, by name, so that nothing beside them can go with them.
/// (Ones a `PLOCEUS_…_HOME` points to are left alone.)
fn places() -> Vec<PathBuf> {
    let data = crate::browser_setup::data();
    let mut all: Vec<PathBuf> = ["agent", "alerts", "browser"].map(|n| data.join(n)).into();
    all.extend(crate::app::config_dir());
    all.extend(crate::thumb_cache::dir().parent().map(|p| p.to_path_buf()));
    // (With no home folder set they would be relative, to anywhere.)
    all.retain(|p| p.is_absolute());
    all
}

/// Start the one that will take over. This one then has to close.
pub fn begin() -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Couldn’t reset Ploceus: {e}");
    let exe = std::env::current_exe().map_err(fail)?;
    let mut next = Command::new(exe).arg(FRESH).stdin(Stdio::piped()).spawn().map_err(fail)?;
    // Held until this process ends, which is what the other waits for.
    std::mem::forget(next.stdin.take());
    Ok(())
}

/// What could not be deleted, to be said once there is a window.
static LEFT: OnceLock<String> = OnceLock::new();

pub fn left() -> Option<&'static str> {
    LEFT.get().map(String::as_str)
}

/// As the app starts, before it reads anything: whether this is the second one, its work done.
pub fn finish() {
    if !std::env::args().any(|a| a == FRESH) {
        return;
    }
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    let left = wipe(&places(), Duration::from_secs(10));
    if !left.is_empty() {
        let names: Vec<_> = left.iter().map(|p| crate::home::short_path(p)).collect();
        let _ = LEFT.set(format!("Couldn’t delete {}.", names.join(", ")));
    }
}

/// Delete these, trying again for up to `patience`: the agent and the browser take a moment to
/// close, and may write until they have. What is left.
fn wipe(places: &[PathBuf], patience: Duration) -> Vec<PathBuf> {
    let there = || places.iter().filter(|p| p.symlink_metadata().is_ok()).cloned().collect::<Vec<_>>();
    let until = Instant::now() + patience;
    loop {
        for p in there() {
            let _ = std::fs::remove_dir_all(p);
        }
        std::thread::sleep(Duration::from_millis(250));
        let left = there();
        if left.is_empty() || Instant::now() > until {
            return left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_ploceuss_own_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (own, beside) = (dir.path().join("own"), dir.path().join("beside"));
        for d in [&own, &beside] {
            std::fs::create_dir_all(d.join("in")).unwrap();
            std::fs::write(d.join("in/file"), "x").unwrap();
        }
        // A link in it goes, and not what it leads to.
        #[cfg(unix)]
        std::os::unix::fs::symlink(&beside, own.join("link")).unwrap();
        assert!(wipe(&[own.clone(), dir.path().join("never")], Duration::ZERO).is_empty());
        assert!(!own.exists() && beside.join("in/file").exists());
    }

    #[test]
    fn no_place_holds_the_designs() {
        let designs = crate::browser_setup::data().join("unsaved");
        for p in places() {
            assert!(p.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().starts_with("ploceus")), "{p:?}");
            assert!(!designs.starts_with(&p), "{p:?}");
        }
    }
}
