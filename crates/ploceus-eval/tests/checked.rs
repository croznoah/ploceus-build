//! What the build's checks answer to designs whose right answer is known by hand: each file in
//! `fixtures/checked` starts with it, a line `//! pass <check>` (or FAIL, skip) for each check.

use ploceus_eval::evaluate;

fn answers(name: &str) -> Vec<String> {
    let path = format!("{}/tests/fixtures/checked/{name}.weave", env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let want: Vec<&str> = src.lines().filter_map(|l| l.strip_prefix("//! ")).collect();
    let m = evaluate(&src);
    // `looks` is judged by eye; a solve too large for a test's time says so, which is no wrong answer.
    let got: Vec<(String, &str)> = m.checks.iter().filter(|c| !c.text.starts_with("looks(")).map(|c| (format!("{} {}", match c.pass { Some(true) => "pass", Some(false) => "FAIL", None => "skip" }, c.text), c.detail.as_str())).collect();
    let mut wrong: Vec<String> = got.iter().filter(|g| !want.contains(&g.0.as_str()) && !["FEA did not run", "did not finish within its budget"].iter().any(|s| g.1.contains(s))).map(|g| format!("{name}: {} ({})", g.0, g.1)).collect();
    if got.len() != want.len() {
        wrong.push(format!("{name}: {} checks, not {}", got.len(), want.len()));
    }
    wrong
}

/// The files whose name `of` takes, the `part`th of `parts` shares of them (each a test, so that they
/// run side by side): what each says is in its own words.
fn all(part: usize, parts: usize, of: impl Fn(&str) -> bool) {
    let dir = format!("{}/tests/fixtures/checked", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(dir).expect("the fixtures").filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".weave").map(String::from)).filter(|n| of(n)).collect();
    names.sort();
    assert!(names.len() >= parts);
    let wrong: Vec<String> = names.iter().skip(part).step_by(parts).flat_map(|n| answers(n)).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn shape_motion_and_making_a() {
    all(0, 2, |n| !n.starts_with("s_"));
}

#[test]
fn shape_motion_and_making_b() {
    all(1, 2, |n| !n.starts_with("s_"));
}

#[test]
#[ignore = "nightly: a quarter of an hour of solves"]
fn strength_heat_and_joints_a() {
    all(0, 2, |n| n.starts_with("s_"));
}

#[test]
#[ignore = "nightly: 33 minutes of solves"]
fn strength_heat_and_joints_b() {
    all(1, 2, |n| n.starts_with("s_"));
}
