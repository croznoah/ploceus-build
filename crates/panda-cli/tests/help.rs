//! `--help` / `-h` / `panda help <cmd>` print the command's usage and never run it
//! (`panda corpus --help` once started a full corpus run).

use std::process::Command;
use panda_cli_testmods::timing;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_panda")).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn help_prints_usage_and_runs_nothing() {
    for (args, want) in [
        (&["corpus", "--help"][..], "panda corpus ["),
        (&["sweep-all", "-h"][..], "panda sweep-all"),
        (&["bench", "--help"][..], "panda bench"),
        (&["build", "--help"][..], "panda build <file.panda>"),
        (&["help", "render"][..], "panda render <file.panda>"),
        (&["search", "--help"][..], "panda search"),
        (&["--help"][..], "CLI COMMANDS"),
    ] {
        let slow = timing::starved();
        let start = std::time::Instant::now();
        let (code, out) = run(args);
        assert_eq!(code, 0, "{args:?}: {out}");
        assert!(out.contains(want), "{args:?}: {out}");
        assert!(!out.contains("designs,"), "{args:?} ran instead of helping: {out}");
        assert!(start.elapsed().as_secs_f64() < timing::scale(5.0, slow), "{args:?} took {:?}", start.elapsed());
    }
    let (code, out) = run(&["help", "nope"]);
    assert_eq!(code, 0);
    assert!(out.contains("no command `nope`"), "{out}");
}
