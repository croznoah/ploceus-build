//! Validation at scale, CI-sized: the corpus sample builds as its manifest says (valid within
//! budget, or the same known failure), the parameter sweep over the sample stays above 99%
//! valid with no failures, neither refuses more than its recorded baseline, and the physical
//! coupons still predict what `corpus/physical/predictions.tsv` says.
//!
//! The full runs: `panda corpus`, `panda sweep-all` (see corpus/README.md).

use std::process::Command;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn panda(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_panda")).args(args).arg("--root").arg(root()).output().expect("runs panda");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

#[test]
fn the_corpus_sample_builds_as_its_manifest_says_and_refuses_no_more_than_its_baseline() {
    let (ok, text) = panda(&["corpus", "--sample", "--baseline", "--jobs", "3", "--quiet"]);
    println!("{text}");
    assert!(ok, "the corpus sample changed (a design broke, got slow or refuses more):\n{text}");
    assert!(text.lines().any(|l| l == "0 broken, slow or changed"), "{text}");
    assert!(text.contains("refused%") && text.contains("failed%"), "refusals are printed beside failures: {text}");
}

#[test]
fn the_parameter_sweep_over_the_sample_is_valid_and_explains_every_refusal() {
    let (ok, text) = panda(&["sweep-all", "--sample", "--baseline", "--jobs", "3", "--quiet"]);
    println!("{text}");
    assert!(ok, "the sample sweep fell under 99% valid, failed somewhere, or refuses more than its baseline:\n{text}");
    // Every refusal line carries its code and its fix.
    for l in text.lines().filter(|l| l.starts_with("refused ")) {
        assert!(l.contains(": E") && l.contains("; fix: "), "a refusal without a code and a fix: {l}");
    }
    assert!(text.contains("refused%") && text.contains("failed%"), "{text}");
}

/// The TODO's own target (1.9): every example swept across its parameter ranges stays above
/// 99% valid with no failures (up to 8 points per example, ends first, to keep the suite fast;
/// `panda sweep-all --only examples/` runs them all).
#[test]
fn every_example_swept_across_its_ranges_is_valid() {
    let (ok, text) = panda(&["sweep-all", "--only", "examples/", "--max", "8", "--jobs", "3", "--quiet"]);
    println!("{text}");
    assert!(ok, "an example fell under 99% valid or failed somewhere across its ranges:\n{text}");
    let summary = text.lines().find(|l| l.starts_with("panda sweep-all")).unwrap_or_default();
    let designs: usize = summary.split(": ").nth(1).and_then(|s| s.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or(0);
    assert!(designs >= 20, "the examples with ranged params are all swept: {summary}");
    for l in text.lines().filter(|l| l.starts_with("refused ")) {
        assert!(l.contains(": E") && l.contains("; fix: "), "a refusal without a code and a fix: {l}");
    }
}

#[test]
fn the_physical_coupons_still_predict_what_was_recorded() {
    let (ok, text) = panda(&["physical", "check"]);
    assert!(ok, "{text}");
    // The example results log compares: numbers within the tolerance, words by meaning.
    let example = root().join("corpus/physical/results.example.tsv");
    let (ok, text) = panda(&["physical", "compare", example.to_str().unwrap()]);
    assert!(ok, "{text}");
    assert!(text.contains("agree     hook_load `check deflection(hook, at: hook.arm.top) <= 8 mm`: observed 6.1 mm"), "{text}");
    assert!(text.contains("DISAGREE  fits_04 `fit plate.loose`"), "{text}");
    assert!(text.contains("7 results: 6 agree, 1 disagree, 0 unknown"), "{text}");
    // A deflection logged in cm is compared in mm; a line that is not a result is reported.
    let dir = std::env::temp_dir().join(format!("panda-physical-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("results.tsv");
    std::fs::write(&log, "2027-01-10\thook_load\tcheck deflection(hook, at: hook.arm.top) <= 8 mm\t0.6 cm\t\n2027-01-10 hook_load oops\n").unwrap();
    let (ok, text) = panda(&["physical", "compare", log.to_str().unwrap(), "--strict"]);
    assert!(text.contains("agree     hook_load `check deflection(hook, at: hook.arm.top) <= 8 mm`: observed 6 mm"), "{text}");
    assert!(text.contains("unreadable") && text.contains("results.tsv:2"), "{text}");
    assert!(!ok, "--strict fails on an unreadable line");
    let _ = std::fs::remove_dir_all(&dir);
    let (strict_ok, _) = panda(&["physical", "compare", example.to_str().unwrap(), "--strict"]);
    assert!(!strict_ok, "--strict fails on a disagreement");
}

#[test]
fn a_crash_and_a_refusal_are_told_apart_from_a_valid_build() {
    let dir = std::env::temp_dir().join(format!("panda-validation-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.panda");
    std::fs::write(&good, "design t\nparam w = 20 in 10..40\npart a {\n  b = box(w, 10, h: 5)\n}\n").unwrap();
    let refused = dir.join("refused.panda");
    std::fs::write(&refused, "design t\npart a {\n  b = box(10, 10, h: 5)\n  c = fillet b.top.edges 30\n}\n").unwrap();
    let line = |p: &std::path::Path, extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_panda")).arg("classify").arg(p).args(extra).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    assert!(line(&good, &[]).starts_with("PANDA-CLASSIFY\tvalid\t"), "{}", line(&good, &[]));
    assert!(line(&good, &["--set", "w=35"]).starts_with("PANDA-CLASSIFY\tvalid\t"));
    let r = line(&refused, &[]);
    assert!(r.starts_with("PANDA-CLASSIFY\trefused\t") && r.contains("\tE0520\t") && r.contains("fix:"), "{r}");
    let _ = std::fs::remove_dir_all(&dir);
}
