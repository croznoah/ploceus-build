//! `ploceus seqfuzz` and `ploceus limits` end to end, CI-sized (the nightly sizes: docs/agent-dev.md
//! "Metamorphic fuzz").

use std::process::Command;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ploceus(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).arg("--root").arg(root()).env("PLOCEUS_NO_HISTORY", "1").output().expect("runs ploceus");
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ploceus-seqfuzz-limits-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Generated feature sequences build valid or refused with a code and a fix, and the
/// relations (edit near a face transition, reversed selection lists, warm cache) find no two
/// different valid results.
#[test]
fn generated_feature_sequences_build_and_their_relations_hold() {
    let out = tmp("seq");
    let (ok, text) = ploceus(&["seqfuzz", "--seed", "0x5e92", "--n", "6", "--jobs", "3", "--reduce", "0", "--quiet", "--out", out.to_str().unwrap()]);
    println!("{text}");
    assert!(ok, "{text}");
    assert!(text.contains("ploceus seqfuzz seed 0x5e92: 6 programs, 24 builds"), "{text}");
    assert!(!text.contains("language error"), "the generator wrote a program that does not parse: {text}");
    // The programs are kept, to rebuild or reduce by hand.
    assert!(out.join("seq-5e92-0.weave").exists());
    let _ = std::fs::remove_dir_all(&out);
}

/// The size where a design's chamfer starts refusing, found by doubling and bisection, and
/// classed: here the material runs out (geometric).
#[test]
fn limits_bisect_a_chamfer_to_where_it_refuses() {
    let out = tmp("limits").with_extension("tsv");
    let (ok, text) = ploceus(&["limits", "--only", "examples/rib_bracket", "--jobs", "2", "--steps", "4", "--quiet", "--out", out.to_str().unwrap()]);
    println!("{text}");
    assert!(ok, "{text}");
    assert!(text.contains("chamfer  geometric          1"), "{text}");
    let tsv = std::fs::read_to_string(&out).unwrap();
    let row: Vec<&str> = tsv.lines().nth(1).unwrap().split('\t').collect();
    assert_eq!(row[1], "edge");
    let (built, limit): (f64, f64) = (row[4].parse().unwrap(), row[5].parse().unwrap());
    assert!(built >= 1.0 && limit > built, "{row:?}");
    let _ = std::fs::remove_file(&out);
}
