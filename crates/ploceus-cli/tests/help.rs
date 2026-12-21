//! `--help` / `-h` / `ploceus help <cmd>` print the command's usage and never run it
//! (`ploceus corpus --help` once started a full corpus run).

use std::process::Command;
use ploceus_cli_testmods::timing;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn help_prints_usage_and_runs_nothing() {
    for (args, want) in [
        (&["corpus", "--help"][..], "ploceus corpus ["),
        (&["sweep-all", "-h"][..], "ploceus sweep-all"),
        (&["bench", "--help"][..], "ploceus bench"),
        (&["build", "--help"][..], "ploceus build <file.weave>"),
        (&["help", "render"][..], "ploceus render <file.weave>"),
        (&["search", "--help"][..], "ploceus search"),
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
