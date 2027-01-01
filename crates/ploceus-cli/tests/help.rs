//! `--help` / `-h` / `ploceus help <cmd>` print the command's usage and never run it
//! (`ploceus corpus --help` once started a full corpus run).

use std::process::Command;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn help_prints_usage_and_runs_nothing() {
    for (args, want) in [
        (&["corpus", "--help"][..], "ploceus corpus ["),
        (&["sweep-all", "-h"][..], "ploceus sweep-all"),
        (&["build", "--help"][..], "ploceus build <file.weave>"),
        (&["test", "--help"][..], "ploceus test <file.weave>"),
        (&["help", "render"][..], "ploceus render <file.weave>"),
        (&["inspire", "--help"][..], "ploceus inspire"),
        (&["help", "dev"][..], "ploceus seqfuzz"),
        (&["--help"][..], "CLI COMMANDS"),
    ] {
        let (code, out) = run(args);
        assert_eq!(code, 0, "{args:?}: {out}");
        assert!(out.contains(want), "{args:?}: {out}");
        assert!(!out.contains("designs,"), "{args:?} ran instead of helping: {out}");
    }
    let (code, out) = run(&["help", "nope"]);
    assert_eq!(code, 0);
    assert!(out.contains("no command `nope`"), "{out}");
}

/// A command written wrong is told what is wrong and how that command goes, not how all of them do.
#[test]
fn a_wrong_command_is_told_what_is_wrong_with_it() {
    let dir = std::env::temp_dir().join(format!("ploceus-help-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let design = dir.join("d.weave");
    std::fs::write(&design, "param w = 20 in 10..30\npart p { b = box(w, 20, h: 5) }\n").unwrap();
    let d = design.to_str().unwrap();
    for (args, want, others) in [
        (&["render", d][..], "needs the picture to write", "ploceus sweep"),
        (&["biuld", d], "no command `biuld`: did you mean `build`?", "--stl"),
        (&["build"], "`ploceus build` needs a design file", "ploceus sweep"),
        (&["sweep", d, "w"], "`--param w` tries sizes over its range", "ploceus render"),
        (&["sweep", d, "--parm", "w"], "has no option --parm", "ploceus render"),
        (&["build", d, "--set", "v=3"], "no param `v`: the design's are w", "ploceus render"),
        (&["docs", "tpu"], "no topic `tpu`", "ploceus render"),
        (&["test", d, "--time", "soon"], "--time is how long", "ploceus render"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).env("PLOCEUS_WARM", "off").env("PLOCEUS_NO_HISTORY", "1").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && said.contains(want) && !said.contains(others), "{args:?}: {said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Words after a topic pick its lines, under the heading they stand under.
#[test]
fn docs_are_searched_by_words() {
    let (code, all) = run(&["docs", "materials"]);
    let (found, tpu) = run(&["docs", "materials", "tpu"]);
    assert_eq!((code, found), (0, 0));
    assert!(tpu.contains("TPU") && tpu.contains("THE TABLE") && tpu.len() * 3 < all.len(), "{tpu}");
    let (code, _) = run(&["docs", "materials", "nonsense"]);
    assert_eq!(code, 2);
}
