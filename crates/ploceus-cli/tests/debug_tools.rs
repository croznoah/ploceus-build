//! `ploceus explain`, `ploceus reduce` and `ploceus corpus --codes` end to end (docs/agent-dev.md).
//! This test binary runs `ploceus` and links nothing else, so it builds in seconds.

use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).env("PLOCEUS_NO_HISTORY", "1").output().unwrap();
    (out.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ploceus-debug-tools-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A fillet with no room: the pocket leaves walls 2 mm thick and the fillet is 1.5 mm, so the
/// rounds from both sides of the wall's top would meet (a refusal that is right, not a gap in
/// the kernel). Padded with a part, a param and a check that have nothing to do with it.
const WALL: &str = "design wall_test
param w = 30 in 20..40
param gap = 2
// the tray
part tray material PETG {
  body = box(w, 20, h: 10)
  pocket = cut box(w - 2 * gap, 20 - 2 * gap, h: 8) on body.top
  r = fillet body.top.edges 1.5
}
part lid material PETG {
  plate = box(w, 20, h: 2)
  grip = add cylinder(d: 6, h: 3) on plate.top
}
check width(tray) >= 10
";

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn explain_gives_the_kernel_call_its_operands_and_a_test_that_fails_the_same() {
    let d = dir("explain");
    let f = d.join("wall.weave");
    std::fs::write(&f, WALL).unwrap();
    let out = d.join("out");
    let (code, text) = run(&["explain", s(&f), "--out", s(&out)]);
    assert_eq!(code, 0, "{text}");
    for want in [
        "explain tray.r in ",
        "error[E0520] tray.r: the result would have zero thickness",
        ">> r ",
        "== kernel: blend_sized failed (its record is the error's)",
        "= kernel: fillet, junction-check (zero-thickness): body.top (plane)",
        "signature: fillet/junction-check/zero-thickness[edge:line,face:plane]",
        "call: blend_sized(&b, &[EdgeId(",
        "BlendKind::Fillet, Size::constant(1.5), \"r\")",
        "failure point: (0, -9, 10) (from the kernel's record)",
        "== operand b: 30 x 20 x 10 mm",
        "body.top",
        "replay from the dumps: fails the same way",
        "fn repro_tray_r()",
        "pictures: ",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
    let brep = std::fs::read_to_string(out.join("tray_r-b.brep")).unwrap();
    assert!(brep.starts_with("ploceus-brep 1\nsurfaces "), "{}", &brep[..40]);
    assert!(std::fs::read_to_string(out.join("repro_test.rs")).unwrap().contains("dump::load"));
    // The failure snapshot, with the kernel's record as data.
    let json = std::fs::read_to_string(out.join("fixture/failure.json")).unwrap();
    assert!(json.contains("\"stage\": \"junction-check\"") && json.contains("\"tag\": \"body.top\""), "{json}");
    assert!(std::fs::read_to_string(out.join("fixture/call.txt")).unwrap().starts_with("blend_sized Fillet \"r\""));
    for png in ["overview.png", "close.png"] {
        assert!(std::fs::metadata(out.join(png)).unwrap().len() > 1000, "{png}");
    }
    // A design that builds: nothing to explain.
    let ok = d.join("ok.weave");
    std::fs::write(&ok, "design ok\npart a {\n  b = box(10, 10, h: 5)\n}\n").unwrap();
    let (code, text) = run(&["explain", s(&ok), "--no-render", "--out", s(&out)]);
    assert_eq!((code, text.trim()), (0, "nothing to explain: the design builds with no errors"));
    // An evaluator refusal: no kernel call, the part before the line.
    let face = d.join("face.weave");
    std::fs::write(&face, "design f\npart a {\n  b = box(10, 10, h: 5)\n  c = add box(2, 2, h: 2) on b.nowhere\n}\n").unwrap();
    let (code, text) = run(&["explain", s(&face), "--no-render", "--out", s(&out)]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("no kernel operation failed for it") && text.contains("== operand part: 10 x 10 x 5 mm"), "{text}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn reduce_keeps_the_refusal_and_drops_the_rest() {
    let d = dir("reduce");
    let f = d.join("wall.weave");
    std::fs::write(&f, WALL).unwrap();
    let small = d.join("small.weave");
    let emit = d.join("repro");
    let (code, text) = run(&["reduce", s(&f), "--keep", "E0520", "-o", s(&small), "--emit", s(&emit), "--time", "120s", "--jobs", "2"]);
    assert_eq!(code, 0, "{text}");
    // The same kernel failure, not just the same code, and its reproduction.
    assert!(text.contains("same failure: E0520 fillet/junction-check/zero-thickness[edge:line,face:plane]"), "{text}");
    for f in ["repro.weave", "b.brep", "call.txt", "failure.json", "regression.rs"] {
        assert!(emit.join(f).exists(), "{f} not written:\n{text}");
    }
    let test = std::fs::read_to_string(emit.join("regression.rs")).unwrap();
    assert!(test.contains("fillet/junction-check/zero-thickness"), "{test}");
    // The test reads the promoted fixture (kept in git), not this scratch folder.
    assert!(test.contains("tests/fixtures/") && !test.contains(&format!("{:?}", s(&emit))), "{test}");
    assert!(text.starts_with(&format!("reduced {}: ", s(&f))), "{text}");
    assert!(text.contains("still: refused:E0520: E0520 tray.r: the result would have zero thickness"), "{text}");
    let out = std::fs::read_to_string(&small).unwrap();
    // The lid, the check, the comment and the params are gone; the fillet and the pocket stay.
    for gone in ["lid", "check", "//", "param", "design"] {
        assert!(!out.contains(gone), "{gone} left in:\n{out}");
    }
    assert!(out.contains("fillet") && out.contains("cut box("), "{out}");
    assert!(out.len() < WALL.len() / 2, "{out}");
    // No temporary files left beside the design.
    let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("reduce")).collect();
    assert!(left.is_empty(), "{left:?}");
    // A design that does not show the problem is said, exit 2.
    let ok = d.join("ok.weave");
    std::fs::write(&ok, "design ok\npart a {\n  b = box(10, 10, h: 5)\n}\n").unwrap();
    let (code, text) = run(&["reduce", s(&ok), "--keep", "E0520"]);
    assert_eq!(code, 2, "{text}");
    assert!(text.starts_with("not reproduced: ") && text.contains("came to valid"), "{text}");
    let (code, text) = run(&["reduce", s(&ok)]);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("--keep is needed"), "{text}");
    let (code, text) = run(&["reduce", s(&ok), "--keep", "E0520", "--tme", "5s"]);
    assert_eq!(code, 2, "{text}");
    assert!(text.starts_with("`--tme` is not an option here"), "{text}");
    let (code, text) = run(&["explain", s(&ok), "--featur", "a.b"]);
    assert_eq!(code, 2, "{text}");
    assert!(text.starts_with("`--featur` is not an option here"), "{text}");
    // Options before the file, as a hurried caller writes them, work; an option without its
    // value, a bad number or two files are usage errors, not silently ignored.
    let (code, text) = run(&["reduce", "--keep", "E0520", s(&ok)]);
    assert_eq!(code, 2, "{text}");
    assert!(text.starts_with("not reproduced: "), "{text}");
    for (args, want) in [
        (vec!["reduce", s(&ok), "--keep"], "`--keep` needs a value"),
        (vec!["reduce", s(&ok), "--keep", "E0520", "--jobs", "many"], "--jobs takes a whole number"),
        (vec!["reduce", s(&ok), "--keep", "E0520", "--cap", "soon"], "--cap takes seconds"),
        (vec!["reduce", s(&ok), s(&f), "--keep", "E0520"], "one design at a time"),
        (vec!["explain", s(&ok), "--feature"], "`--feature` needs a value"),
        (vec!["explain", "--no-render"], "no design file given"),
        (vec!["explain", s(&ok), "--time", "never"], "--time takes seconds"),
    ] {
        let (code, text) = run(&args);
        assert_eq!(code, 2, "{args:?}: {text}");
        assert!(text.starts_with(want), "{args:?}: {text}");
    }
    let (code, text) = run(&["explain", "--no-render", "--out", s(&d.join("o")), s(&ok)]);
    assert_eq!((code, text.trim()), (0, "nothing to explain: the design builds with no errors"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn corpus_codes_reads_the_manifest_without_building() {
    let d = dir("codes");
    std::fs::create_dir_all(d.join("corpus")).unwrap();
    let line = |n: &str, e: &str| format!("{n}\tcorpus/{n}.weave\tcorpus\t-\t{e}\t1000\t\n");
    let manifest = [line("a", "valid"), line("b", "refused:E0520"), line("c", "refused:E0520+E0904"), line("d", "invalid")].concat();
    std::fs::write(d.join("corpus/manifest.tsv"), manifest).unwrap();
    let start = std::time::Instant::now();
    let (code, text) = run(&["corpus", "--root", s(&d), "--codes"]);
    assert_eq!(code, 0, "{text}");
    assert!(start.elapsed().as_secs() < 5, "it built something: {text}");
    assert!(text.starts_with("codes as recorded in corpus/manifest.tsv (4 designs"), "{text}");
    assert!(text.contains("E0520 (refused)        x2    b, c"), "{text}");
    assert!(text.contains("E0904 (refused)        x1    c") && text.contains("invalid                x1    d"), "{text}");
    let (_, text) = run(&["corpus", "--root", s(&d), "--codes", "--only", "E0904"]);
    assert!(text.contains("(1 designs") && !text.contains("    b"), "{text}");
    // With `--only`, every design it picks by its file (what explain and reduce take), none cut.
    let many: String = (0..12).map(|k| line(&format!("m{k:02}"), "refused:E0514")).collect();
    std::fs::write(d.join("corpus/manifest.tsv"), many).unwrap();
    let (_, text) = run(&["corpus", "--root", s(&d), "--codes"]);
    assert!(text.contains("m07 (+4 more: --only E0514 lists them)"), "{text}");
    let (_, text) = run(&["corpus", "--root", s(&d), "--codes", "--only", "E0514"]);
    assert!(text.contains("corpus/m00.weave, ") && text.contains("corpus/m11.weave") && !text.contains("more"), "{text}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_tools_have_help() {
    for (cmd, want) in [("reduce", "ploceus reduce <file.weave> --keep"), ("explain", "ploceus explain <file.weave>")] {
        let (code, text) = run(&[cmd, "--help"]);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains(want), "{text}");
    }
}

/// A build that runs on is stopped: `explain --time`, and a `ploceus classify` child whose
/// runner was killed (it stops itself after `PLOCEUS_CLASSIFY_CAP_S`).
#[test]
fn builds_that_run_on_are_stopped() {
    let d = dir("stop");
    let f = d.join("wall.weave");
    std::fs::write(&f, WALL).unwrap();
    let (code, text) = run(&["explain", s(&f), "--no-render", "--time", "0.001s", "--out", s(&d.join("o"))]);
    assert_eq!(code, 1, "{text}");
    assert!(text.starts_with("the build did not finish in 0.001 s: stopped"), "{text}");
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(["classify", s(&f)]).env("PLOCEUS_CLASSIFY_CAP_S", "0.001").output().unwrap();
    assert_eq!(out.status.code(), Some(124), "{out:?}");
    // A reduce killed part way leaves its tries beside the design; the next one removes them
    // (a process that is gone: no pid is this large).
    let stale = d.join(".ploceus-reduce-4294967-3.tmp");
    std::fs::write(&stale, "x").unwrap();
    let ok = d.join("ok.weave");
    std::fs::write(&ok, "design ok\npart a {\n  b = box(10, 10, h: 5)\n}\n").unwrap();
    let _ = run(&["reduce", s(&ok), "--keep", "E0520"]);
    if Path::new("/proc/self").exists() {
        assert!(!stale.exists(), "the stale try is still there");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// The bisect script's argument handling (a real search builds `ploceus` at each commit, which
/// is minutes per step: run by hand, see docs/agent-dev.md).
#[test]
fn bisect_script_refuses_bad_arguments_without_building() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/bisect-design.sh");
    let sh = |args: &[&str]| {
        let out = Command::new("bash").arg(&script).args(args).output().unwrap();
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout))
    };
    let (code, text) = sh(&[]);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("usage: tools/bisect-design.sh <design.weave>"), "{text}");
    let (code, text) = sh(&["/no/such/design.weave"]);
    assert_eq!((code, text.trim()), (2, "bisect-design: no such file: /no/such/design.weave"));
    let d = dir("bisect");
    let f = d.join("a.weave");
    std::fs::write(&f, WALL).unwrap();
    let (code, text) = sh(&[s(&f), "--bad", "no-such-revision-xyz"]);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("no commit no-such-revision-xyz"), "{text}");
    // Two searches with one state directory would share its worktree and design copy: the
    // second is refused at once.
    let state = d.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let mut holder = Command::new("flock").arg(state.join("lock")).args(["-c", "echo locked; sleep 30"]).stdout(std::process::Stdio::piped()).spawn().unwrap();
    // Only once it holds the lock (else the script would take it and start building).
    let mut said = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(holder.stdout.take().unwrap()), &mut said).unwrap();
    assert_eq!(said.trim(), "locked");
    let out = Command::new("bash").arg(&script).arg(&f).env("BISECT_STATE", &state).output().unwrap();
    let _ = holder.kill();
    let _ = holder.wait();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(2), "{text}");
    assert!(text.contains("another bisect-design is running"), "{text}");
    let (code, text) = sh(&["--help"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Binary search") || text.contains("binary search"), "{text}");
    let _ = std::fs::remove_dir_all(&d);
}
