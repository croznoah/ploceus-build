//! The speed budget: no corpus design builds more than 20% slower than its recorded budget
//! (`crates/ploceus-cli/bench/budget.tsv`, see `ploceus bench`). Run alone in its own test binary,
//! so no other test competes for the processor while it times builds.

use std::process::Command;
use std::sync::Mutex;

/// The tests here time builds: one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "the budgets were recorded on Linux, where starting a process costs less")]
fn every_corpus_design_builds_within_its_budget() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).arg("bench").arg("--root").arg(root()).output().expect("runs ploceus bench");
    let text = String::from_utf8_lossy(&out.stdout);
    println!("{text}");
    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "a design got slower than its budget (re-record with `ploceus bench --update` only if that is intended):\n{text}");
    assert!(text.contains(" 0 regressed"), "{text}");
}

#[test]
fn a_slowdown_past_the_limit_fails() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // A budget for sensor_box at half its recorded cost: the build now looks twice as slow.
    let budget = std::fs::read_to_string(root().join("crates/ploceus-cli/bench/budget.tsv")).unwrap();
    let line = budget.lines().find(|l| l.starts_with("examples/sensor_box.weave\t")).expect("sensor_box has a budget");
    let cost: f64 = line.split('\t').nth(1).unwrap().parse().unwrap();
    let tmp = std::env::temp_dir().join(format!("ploceus-bench-{}.tsv", std::process::id()));
    std::fs::write(&tmp, format!("examples/sensor_box.weave\t{:.4}\t0\n", cost / 2.0)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus"))
        .args(["bench", "--only", "examples/sensor_box.weave", "--budget"])
        .arg(&tmp)
        .arg("--root")
        .arg(root())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{text}");
    assert!(text.contains("REGRESSED: examples/sensor_box.weave") && text.contains("slowest lines:"), "{text}");
}
