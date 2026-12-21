//! The commit the app is built from, for Settings › About (`PLOCEUS_COMMIT`,
//! `PLOCEUS_COMMIT_DATE`; empty outside a git checkout).

use std::process::Command;

fn git(args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn main() {
    let commit = git(&["rev-parse", "--short=10", "HEAD"]);
    let date = git(&["log", "-1", "--format=%cs"]);
    println!("cargo:rustc-env=PLOCEUS_COMMIT={commit}");
    println!("cargo:rustc-env=PLOCEUS_COMMIT_DATE={date}");
    let dir = git(&["rev-parse", "--absolute-git-dir"]);
    if !dir.is_empty() {
        // A commit or checkout moves HEAD and appends to its log.
        println!("cargo:rerun-if-changed={dir}/HEAD");
        println!("cargo:rerun-if-changed={dir}/logs/HEAD");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
