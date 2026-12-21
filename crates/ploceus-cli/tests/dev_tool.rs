//! `scripts/dev` (hot reload for agents, docs/agent-dev.md): its Python tests, run against a
//! fake worktree with a fake cargo and ploceus, so they take seconds and never touch target/.

use std::process::Command;

#[test]
fn dev_tool_tests_pass() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("scripts/test_dev.py");
    let out = match Command::new("python3").arg("-W").arg("ignore").arg(&script).current_dir(&root).output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: python3 not runnable ({e})");
            return;
        }
    };
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "scripts/test_dev.py failed:\n{text}");
}
