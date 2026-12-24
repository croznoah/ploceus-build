//! Captured agent attempts: every design an agent built during a run that came out with an
//! error or a refusal, not only its final design, kept with its digest so the refusals agents
//! actually meet are counted and grouped (`ploceus cluster`).
//!
//! With `PLOCEUS_CAPTURE_ATTEMPTS=<dir>` set, `ploceus build` and `ploceus render` (and so the
//! `ploceus mcp` build tool) save each such build to `<dir>/<hash>/`: the design's `.weave`
//! files as they were built, `digest.txt`, `meta.tsv` (main file, who captured it, when) and
//! `record.tsv` (its failure record). The hash is of the files' names and contents, so the
//! same design built twice is kept once. The agent workbench (`ui/agent/workbench.py`, the
//! eval's default shell) writes the same layout without `record.tsv`; reading the folder
//! classifies those (`ploceus classify`) and writes it.
//!
//! The eval harness (`agent-eval/run.py`) captures into `corpus/attempts/` ([`DEFAULT_DIR`]).

use super::outcome::{Status, classify};
use super::signature::{self, Record};
use std::path::{Path, PathBuf};

pub const ENV: &str = "PLOCEUS_CAPTURE_ATTEMPTS";
pub const DEFAULT_DIR: &str = "corpus/attempts";

/// FNV-1a (64 bits) of the files' names and contents, in name order: the attempt's folder
/// name (the workbench computes the same).
pub fn hash(files: &[(String, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (name, data) in sorted {
        for &b in name.as_bytes().iter().chain([0u8].iter()).chain(data.iter()).chain([0u8].iter()) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    format!("{h:016x}")
}

/// The design's files: the main file, the other `.weave` files beside it, and those under
/// `parts/` and `lib/` (a multi-file design), names relative to its folder.
fn design_files(main: &Path) -> Vec<(String, Vec<u8>)> {
    let dir = main.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut out = Vec::new();
    fn walk(d: &Path, base: &Path, deep: bool, out: &mut Vec<(String, Vec<u8>)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if deep || name == "parts" || name == "lib" {
                    walk(&p, base, true, out);
                }
            } else if name.ends_with(".weave")
                && !name.starts_with('.')
                && out.len() < 64
                && let (Ok(rel), Ok(data)) = (p.strip_prefix(base), std::fs::read(&p))
            {
                out.push((rel.to_string_lossy().replace('\\', "/"), data));
            }
        }
    }
    walk(dir, dir, false, &mut out);
    if !out.iter().any(|(n, _)| Path::new(n) == main.file_name().map(Path::new).unwrap_or(main))
        && let Ok(data) = std::fs::read(main)
    {
        out.push((main.file_name().unwrap_or_default().to_string_lossy().into_owned(), data));
    }
    out
}

/// After a build: when `PLOCEUS_CAPTURE_ATTEMPTS` is set and the build has an error (a refusal,
/// an invalid solid, a timeout), the design is kept there with its digest. Never fails the
/// build: a capture that cannot be written is skipped.
pub fn capture(path: &str, model: &ploceus_eval::Model, digest: &str) {
    let Some(dir) = std::env::var_os(ENV).filter(|d| !d.is_empty()).map(PathBuf::from) else { return };
    let o = classify(model, false);
    if o.status == Status::Valid {
        return;
    }
    let main = Path::new(path);
    let files = design_files(main);
    if files.is_empty() {
        return;
    }
    let at = dir.join(hash(&files));
    if at.join("meta.tsv").exists() {
        return;
    }
    let main_name = main.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(&at)?;
        for (n, data) in &files {
            let p = at.join(n);
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(p, data)?;
        }
        std::fs::write(at.join("digest.txt"), digest)?;
        let src = std::fs::read_to_string(main).ok();
        let status = if o.status == Status::Refused { "refused" } else { o.status.word() };
        let id = at.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let r = signature::design_record("attempt", &id, status, &o.codes, &o.detail, src.as_deref(), &format!("ploceus explain {}", at.join(&main_name).display()));
        std::fs::write(at.join("record.tsv"), format!("{}\n{}\n", signature::HEADER, r.line()))?;
        // Written last: an attempt with meta.tsv is complete.
        std::fs::write(at.join("meta.tsv"), format!("main\t{main_name}\nsource\tploceus\nwhen\t{}\n", super::history::today()))
    };
    let _ = write();
}

/// The main file of a captured attempt.
fn main_of(at: &Path) -> PathBuf {
    let meta = std::fs::read_to_string(at.join("meta.tsv")).unwrap_or_default();
    let main = meta.lines().find_map(|l| l.strip_prefix("main\t")).unwrap_or("design.weave");
    at.join(main.trim())
}

/// The failure records of every attempt in `dir`; one without its record (captured by the
/// workbench) is classified now and its record written.
pub fn records(dir: &Path) -> Vec<Record> {
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.join("meta.tsv").exists()).collect()).unwrap_or_default();
    subs.sort();
    let exe = super::pool::exe();
    let mut out = Vec::new();
    for at in subs {
        let rec = at.join("record.tsv");
        if let Some(r) = std::fs::read_to_string(&rec).ok().and_then(|t| signature::parse_all(&t).into_iter().next()) {
            out.push(r);
            continue;
        }
        let main = main_of(&at);
        let (o, _) = super::pool::build_with(&exe, &main, &[], false, std::time::Duration::from_secs(120), &[]);
        if o.status == Status::Valid {
            // It builds valid now: still an attempt that once refused, but nothing to group.
            continue;
        }
        let status = if o.status == Status::Refused { "refused" } else { o.status.word() };
        let id = at.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&main).ok();
        let r = signature::design_record("attempt", &id, status, &o.codes, &o.detail, src.as_deref(), &format!("ploceus explain {}", main.display()));
        let _ = std::fs::write(&rec, format!("{}\n{}\n", signature::HEADER, r.line()));
        out.push(r);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_of_names_and_contents_in_name_order() {
        let a = vec![("design.weave".to_string(), b"part a material PLA {}".to_vec()), ("parts/x.weave".to_string(), b"x".to_vec())];
        let b = vec![a[1].clone(), a[0].clone()];
        assert_eq!(hash(&a), hash(&b));
        assert_ne!(hash(&a), hash(&[a[0].clone()]));
        // The same function as ui/agent/workbench.py's attempt_hash (checked there too).
        assert_eq!(hash(&[("design.weave".to_string(), b"x".to_vec())]), "7529c107f754bb85");
    }
}
