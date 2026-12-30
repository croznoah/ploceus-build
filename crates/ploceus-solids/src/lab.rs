//! The kernel lab's cases: every outermost kernel operation real designs perform, recorded with
//! its operands, so a kernel change can be judged on all of them at once without the language
//! (`examples/lab.rs`, `scripts/lab`, docs/agent-dev.md).
//!
//! With `PLOCEUS_RECORD=<dir>` set, every outermost boolean, feature boolean, blend, shell and
//! rest-of-outline check, successful or not, is written to `<dir>/<hash>.case`: deflated text, the
//! design's name, the call ([`Call::to_line`]) and each operand ([`crate::dump`]). The hash is of
//! the call and operands, so the same operation in twenty variants of a design is one case.

use crate::capture::Call;
use crate::topo::Body;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Between a case's sections (never in a dump or a call line).
pub const SEP: char = '\u{1e}';

/// The folder operations are recorded to (`PLOCEUS_RECORD=<dir>`), read once.
pub fn record_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("PLOCEUS_RECORD").filter(|s| !s.is_empty()).map(PathBuf::from)).as_deref()
}

/// The design this process builds: its last `.weave` argument.
fn design() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| std::env::args().filter(|a| a.ends_with(".weave")).last().unwrap_or_else(|| "?".into()))
}

/// FNV-1a: stable between builds and machines, unlike the standard library's hasher.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Records one operation. Problems go to stderr: recording never changes what the operation returns.
pub fn record(dir: &Path, call: &Call, operands: &[&Body]) {
    let mut text = call.to_line();
    for b in operands {
        text.push(SEP);
        text.push_str(&crate::dump::save(b));
    }
    let path = dir.join(format!("{:016x}.case", hash(&text)));
    if path.exists() {
        return;
    }
    let packed = miniz_oxide::deflate::compress_to_vec(format!("{}{SEP}{text}", design()).as_bytes(), 3);
    // Written aside then renamed: builds record in parallel.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let done = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&tmp, packed)).and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(e) = done {
        eprintln!("PLOCEUS_RECORD: could not write {}: {e}", path.display());
    }
}
