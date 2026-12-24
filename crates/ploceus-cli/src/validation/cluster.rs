//! `ploceus cluster`: refusals and failures from every source grouped into families by
//! signature (operation, stage, surface kinds, geometry class; see [`super::signature`]),
//! largest first (families with failures before those that only refuse), each with its count
//! and one representative to reproduce.
//!
//!     ploceus cluster [source ...] [--root dir] [--top n] [--refusals | --failures]
//!
//! A source is any of: a failure-record file (`fuzz_nightly --out`, kept under
//! `corpus/refusals/`), a results file (`ploceus corpus` / `ploceus sweep-all` write
//! `target/validation/*.tsv`), the corpus manifest (its known failures), or a folder of
//! captured agent attempts (`PLOCEUS_CAPTURE_ATTEMPTS`, see [`super::attempts`]). With none, every
//! one of those found under the root. Exit 0 (2 on a usage error or no source).

use super::signature::{self, Record};
use super::{attempts, flag, manifest, results};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What a source file holds, by its first line.
enum Kind {
    Records,
    Results,
    Manifest,
}

fn kind_of(text: &str) -> Option<Kind> {
    let first = text.lines().next().unwrap_or("");
    if first.starts_with("# ploceus failure records") {
        Some(Kind::Records)
    } else if first.starts_with("# ploceus build results") {
        Some(Kind::Results)
    } else if first.starts_with("# The Ploceus corpus") {
        Some(Kind::Manifest)
    } else {
        None
    }
}

/// The known failures a manifest records, as records.
pub fn manifest_records(root: &Path, text: &str) -> Vec<Record> {
    manifest::parse(text)
        .into_iter()
        .filter(|e| e.expect != "valid" && e.expect != "new")
        .map(|e| {
            let x = super::corpus::Expected::parse(&e.expect);
            let outcome = x.outcome();
            let (status, codes) = outcome.split_once(':').unwrap_or((outcome.as_str(), ""));
            let codes: Vec<String> = codes.split('+').filter(|c| !c.is_empty()).map(str::to_string).collect();
            let src = std::fs::read_to_string(root.join(&e.path)).ok();
            signature::design_record("corpus", &e.name, status, &codes, &e.note, src.as_deref(), &format!("ploceus explain {}", e.path))
        })
        .collect()
}

/// The records in one source (a file or an attempts folder), and what it was.
pub fn read_source(root: &Path, p: &Path) -> Result<(Vec<Record>, String), String> {
    if p.is_dir() {
        let rs = attempts::records(p);
        return Ok((rs, "captured attempts".into()));
    }
    let text = std::fs::read_to_string(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    match kind_of(&text) {
        Some(Kind::Records) => Ok((signature::parse_all(&text), "failure records".into())),
        Some(Kind::Results) => Ok((results::parse_all(&text).iter().filter_map(|r| r.record(root)).collect(), "build results".into())),
        Some(Kind::Manifest) => Ok((manifest_records(root, &text), "corpus manifest".into())),
        None => Err(format!("{}: not a failure-record, results or manifest file", p.display())),
    }
}

/// The sources found under the root when none are given.
pub fn default_sources(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let files_in = |d: PathBuf| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "tsv")).collect()).unwrap_or_default();
        v.sort();
        v
    };
    let validation = files_in(root.join("target/validation"));
    // A corpus run's results stand for the manifest (the same designs, as they build now).
    if !validation.iter().any(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("corpus-"))) {
        out.push(root.join(manifest::FILE));
    }
    out.extend(validation);
    out.extend(files_in(root.join("corpus/refusals")));
    let a = root.join(attempts::DEFAULT_DIR);
    if a.is_dir() {
        out.push(a);
    }
    out.retain(|p| p.exists());
    out
}

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let top: usize = flag(args, "--top").and_then(|s| s.parse().ok()).unwrap_or(30);
    let has = |a: &str| args.iter().any(|x| x == a);
    let mut given: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" | "--top" => i += 2,
            "--refusals" | "--failures" => i += 1,
            a if a.starts_with("--") => {
                eprintln!("ploceus cluster: unknown option {a}\nusage: ploceus cluster [source ...] [--root dir] [--top n] [--refusals | --failures]");
                return ExitCode::from(2);
            }
            a => {
                given.push(PathBuf::from(a));
                i += 1;
            }
        }
    }
    let sources = if given.is_empty() { default_sources(&root) } else { given };
    if sources.is_empty() {
        eprintln!("ploceus cluster: no sources (give record, results or manifest files, or an attempts folder)");
        return ExitCode::from(2);
    }
    let mut all: Vec<Record> = Vec::new();
    let mut o = String::new();
    for p in &sources {
        match read_source(&root, p) {
            Ok((rs, what)) => {
                let _ = writeln!(o, "  {}: {what}, {} records", p.display(), rs.len());
                all.extend(rs);
            }
            Err(e) => {
                eprintln!("ploceus cluster: {e}");
                return ExitCode::from(2);
            }
        }
    }
    let mut all = distinct_cases(all);
    if has("--refusals") {
        all.retain(Record::is_refusal);
    } else if has("--failures") {
        all.retain(|r| !r.is_refusal());
    }
    print!("{}", report(&all, &o, top));
    ExitCode::SUCCESS
}

/// Each case once, however many sources hold it: a design (corpus, sweep point, attempt) by
/// its source, name and status (a sample run's results repeat the full run's, the manifest
/// repeats a corpus run's), a fuzz failure by its case, operation and message. Fuzz refusals
/// are kept as they are: a record file already merged them by signature with a count.
pub fn distinct_cases(all: Vec<Record>) -> Vec<Record> {
    let mut seen = std::collections::HashSet::new();
    all.into_iter()
        .filter(|r| {
            if r.source == "fuzz" && r.is_refusal() {
                return true;
            }
            let key = if r.source == "fuzz" { format!("fuzz\t{}\t{}\t{}\t{}", r.id, r.status, r.op, r.message) } else { format!("{}\t{}\t{}", r.source, r.id, r.status) };
            seen.insert(key)
        })
        .collect()
}

/// The report: a summary line, the sources, then the families.
pub fn report(all: &[Record], sources: &str, top: usize) -> String {
    let fams = signature::families(all);
    let total: usize = all.iter().map(|r| r.count).sum();
    let refused: usize = all.iter().filter(|r| r.is_refusal()).map(|r| r.count).sum();
    let mut o = format!("ploceus cluster: {total} cases ({refused} refused, {} failed) in {} families\n", total - refused, fams.len());
    o += sources;
    for (k, f) in fams.iter().take(top).enumerate() {
        let r = f.representative;
        let _ = writeln!(o, "{:3}. x{:<5} {} failed, {} refused   {}   [{}]", k + 1, f.count, f.failures, f.refusals, f.signature, f.sources.join(", "));
        let _ = writeln!(o, "       e.g. {} ({}): {}", r.id, r.status, r.message.chars().take(220).collect::<String>());
        let _ = writeln!(o, "       repro: {}", r.repro);
        if f.kinds.len() > 1 {
            let _ = writeln!(o, "       {} messages: {}", f.kinds.len(), f.kinds.iter().take(3).map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "));
        }
    }
    if fams.len() > top {
        let _ = writeln!(o, "... {} more families (--top {})", fams.len() - top, fams.len());
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(source: &str, id: &str, status: &str, op: &str, msg: &str) -> Record {
        Record { source: source.into(), id: id.into(), status: status.into(), op: op.into(), stage: signature::stage(msg).into(), surfaces: "cyl|spline".into(), class: "loft".into(), count: 1, message: msg.into(), repro: format!("replay {id}") }
    }

    #[test]
    fn families_group_by_signature_with_failures_first() {
        let all = vec![
            rec("fuzz", "loft 0x1 1", "refused", "Union", "the shapes touch near (1, 2, 3) (a.side, b.top) without crossing"),
            rec("fuzz", "loft 0x1 2", "refused", "Union", "the shapes touch near (4, 5, 6) (a.top) without crossing"),
            rec("fuzz", "loft 0x1 3", "refused", "Union", "the shapes touch near (7, 8, 9) (b.side) without crossing"),
            rec("fuzz", "loft 0x1 4", "failed", "Intersect", "boolean produced an invalid body: edge 3 is used by 1 coedges"),
        ];
        let deduped = signature::dedup(all.clone());
        // Refusals with one signature become one record with a count; failures stay apart.
        assert_eq!(deduped.len(), 2, "{deduped:?}");
        assert_eq!(deduped[0].count, 3);
        let t = report(&deduped, "", 10);
        assert!(t.starts_with("ploceus cluster: 4 cases (3 refused, 1 failed) in 2 families\n"), "{t}");
        let first = t.lines().nth(1).unwrap();
        assert!(first.contains("x1 ") && first.contains("Intersect | validation | cyl|spline | loft"), "{t}");
        assert!(t.contains("x3     0 failed, 3 refused   Union | contact | cyl|spline | loft"), "{t}");
        assert!(t.contains("repro: replay loft 0x1 1"), "{t}");
    }

    #[test]
    fn a_case_held_by_two_sources_counts_once() {
        let design = |status: &str| Record { source: "corpus".into(), id: "runs/x5/x-hook".into(), status: status.into(), op: "add".into(), stage: "E0514 other".into(), surfaces: "-".into(), class: "E0514".into(), count: 1, message: "E0514 hook.lip: no face".into(), repro: "-".into() };
        let fail = rec("fuzz", "loft 0x1 4", "failed", "Intersect", "mesh not watertight");
        let refusal = rec("fuzz", "loft 0x1 1", "refused", "Union", "the shapes touch near (1, 2, 3)");
        // corpus-full.tsv and corpus-sample.tsv both hold x-hook; two record files the same failure.
        let all = distinct_cases(vec![design("refused"), design("refused"), fail.clone(), fail, refusal.clone(), refusal]);
        assert_eq!(all.len(), 4, "{all:?}");
        let t = report(&all, "", 10);
        assert!(t.contains("x1     0 failed, 1 refused   add | E0514 other"), "{t}");
    }

    #[test]
    fn stages_read_what_went_wrong_not_the_fix() {
        // "change" holds "hang", "around" holds "round": neither is a hang or a blend.
        assert_eq!(signature::stage("`a` has no face `side`; fix: change it to `top`"), "other");
        assert_eq!(signature::stage("only 1 mm of material is left around screw hole `h`"), "other");
        assert_eq!(signature::stage("a fillet of 8 mm does not fit; fix: a smaller round"), "blend");
        assert_eq!(signature::stage("the shapes touch near (1, 2, 3) without crossing"), "contact");
        assert_eq!(signature::stage("HANG loft 1: still running after 30s"), "time");
        assert_eq!(signature::stage("boolean produced an invalid body: edge 0 is used by 1 coedges"), "validation");
    }

    #[test]
    fn messages_lose_their_numbers_and_names() {
        assert_eq!(signature::kind("could not rebuild face b.side(-x): edges cross without a shared vertex near Vec3 { x: 2.4, y: 1 }"), "could not rebuild face <face>: edges cross without a shared vertex near");
        assert_eq!(signature::kind("the result would have zero thickness along an edge near (6.464, 3.964, 15.000)"), "the result would have zero thickness along an edge near");
        assert_eq!(signature::stage("Union: mesh not watertight"), "mesh");
        assert_eq!(signature::feature_op("part a material PLA {\n  b = box(1, 1, h: 1)\n  r = fillet b.top.edges 2\n}\n", "a.r"), "fillet");
        let r = signature::design_record("sweep", "x", "refused", &["E0520".into()], "E0520 a.r: the result would have zero thickness along an edge; fix: smaller", Some("part a material PLA {\n  r = fillet b.edges 2\n}"), "-");
        assert_eq!((r.op.as_str(), r.stage.as_str(), r.class.as_str()), ("fillet", "E0520 thickness", "E0520"));
    }

    #[test]
    fn record_files_merge_and_dedup() {
        let dir = std::env::temp_dir().join(format!("ploceus-cluster-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = dir.join("r.tsv");
        let a = rec("fuzz", "loft 0x1 1", "refused", "Union", "the shapes touch near (1, 2, 3)");
        let b = rec("fuzz", "loft 0x2 9", "refused", "Union", "the shapes touch near (9, 9, 9)");
        assert_eq!(signature::merge_into(&f, vec![a.clone()]).unwrap(), (1, 1));
        // The same signature from another run: no new record, the count grows.
        assert_eq!(signature::merge_into(&f, vec![b]).unwrap(), (1, 0));
        let back = signature::parse_all(&std::fs::read_to_string(&f).unwrap());
        assert_eq!((back.len(), back[0].count, back[0].id.as_str()), (1, 2, "loft 0x1 1"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
