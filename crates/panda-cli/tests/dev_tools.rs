//! The agent dev tools (docs/agent-dev.md): the one-test-binary-per-crate harness,
//! `scripts/check` and `scripts/warm-worktree`, tested by `scripts/tests/test_dev_tools.py`
//! on throwaway workspaces (it builds two tiny crates: about a minute).

use std::process::Command;

#[test]
fn the_dev_tools_pass_their_tests() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = match Command::new("python3").arg(root.join("scripts/tests/test_dev_tools.py")).current_dir(&root).output() {
        Ok(out) => out,
        Err(e) => {
            eprintln!("python3 not found ({e}): the dev tools are not tested here");
            return;
        }
    };
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "scripts/tests/test_dev_tools.py failed:\n{text}");
}
