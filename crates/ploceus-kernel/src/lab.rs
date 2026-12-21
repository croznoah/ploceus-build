//! The kernel lab's cases: every outermost kernel operation real designs perform, recorded with
//! its operands, so a kernel change can be judged on all of them at once without the language
//! (`examples/lab.rs`, `scripts/lab`, docs/agent-dev.md).
//!
//! With `PLOCEUS_RECORD=<dir>` set, every outermost boolean, feature boolean, blend, shell and
//! rest-of-outline check, successful or not, is written to `<dir>/<hash>.case`: deflated text, the
//! design's name, the call ([`Call::to_line`]) and each operand ([`crate::dump`]). The hash is of
//! the call and operands, so the same operation in twenty variants of a design is one case.

use crate::capture::Call;
use crate::snapshot::Fixture;
use crate::topo::Body;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Between a case's sections (never in a dump or a call line).
const SEP: char = '\u{1e}';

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

/// A recorded operation read back: the design it came from, and the call with its operands.
pub fn load(path: &Path) -> Result<(String, Fixture), String> {
    let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let raw = std::fs::read(path).map_err(|e| bad(&e))?;
    let raw = miniz_oxide::inflate::decompress_to_vec(&raw).map_err(|e| bad(&e))?;
    let text = String::from_utf8(raw).map_err(|e| bad(&e))?;
    let mut parts = text.split(SEP);
    let design = parts.next().unwrap_or("?").to_string();
    let call = Call::from_line(parts.next().ok_or_else(|| bad(&"no call"))?)?;
    let operands = parts.map(|t| crate::dump::load(t).map_err(|e| bad(&e))).collect::<Result<Vec<_>, _>>()?;
    if operands.len() != call.operand_names().len() {
        return Err(bad(&"wrong number of operands"));
    }
    Ok((design, Fixture { dir: path.to_path_buf(), call, operands, signature: None, expect: None }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded call reads back whole, and recording it twice keeps one case.
    #[test]
    fn a_case_reads_back() {
        let dir = std::env::temp_dir().join(format!("ploceus-lab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let block = |w: f64, name| crate::extrude(&ploceus_geom::Frame::WORLD, &crate::Profile::rect(w, 3.0), w, &crate::ExtrudeNames { feature: name, top: "top", bottom: "bottom" }).unwrap();
        let (a, b) = (block(2.0, "a"), block(5.0, "b"));
        let call = Call::Boolean { op: crate::BoolOp::Union };
        record(&dir, &call, &[&a, &b]);
        record(&dir, &call, &[&a, &b]);
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(files.len(), 1);
        let (_, f) = load(&files[0]).unwrap();
        assert_eq!(f.call.to_line(), call.to_line());
        assert_eq!(crate::dump::save(&f.operands[1]), crate::dump::save(&b));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
