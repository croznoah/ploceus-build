//! `--pose` on render and probe solves closed loops, and a command refuses an option it does
//! not take (naming the commands that do) instead of ignoring it.

use std::process::Command;

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).current_dir(dir).args(args).env("PLOCEUS_NO_CACHE", "1").output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// A four-bar: crank 15 from (0, 0), coupler to (40, 35), rocker 35 from (40, 0).
const FOUR_BAR: &str = "part crank material PLA {\n  arm = box(6, 21, h: 4) at {x: 0, y: 7.5, z: 0}\n}\npart rocker material PLA {\n  arm = box(6, 41, h: 4) at {x: 40, y: 17.5, z: 0}\n}\npart coupler material PLA {\n  bar = polygon([-3, 13], [3, 12], [43, 32], [37, 38], h: 4) at {z: 4}\n}\nassembly {\n  crank hinge +z at {x: 0, y: 0} range [0, 360]\n  coupler hinge +z at {x: 0, y: 15} on crank\n  rocker hinge +z at {x: 40, y: 0}\n  coupler hinge +z at {x: 40, y: 35} on rocker\n}\n";

#[test]
fn pose_solves_the_loop_and_unknown_options_are_refused() {
    let dir = std::env::temp_dir().join(format!("ploceus-pose-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fb.weave"), FOUR_BAR).unwrap();
    // Render: the loop's other joints are solved and said.
    let (code, out, err) = run(&dir, &["render", "fb.weave", "v.png", "--pose", "crank=90", "--view", "top"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("posed crank=90; moved with it: coupler=") && out.contains("rocker="), "{out}");
    // Probe at a pose: the crank pin at (0, 15) has turned to (-15, 0).
    let (code, out, err) = run(&dir, &["probe", "fb.weave", "-14,0,2", "0,14,2", "--pose", "crank=90"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("-14,0,2: inside crank") && out.contains("0,14,2: empty"), "{out}");
    // As built, the other way round.
    let (_, out, _) = run(&dir, &["probe", "fb.weave", "-14,0,2", "0,14,2"]);
    assert!(out.contains("-14,0,2: empty") && out.contains("0,14,2: inside crank"), "{out}");
    // A part by the name its file gives it, and one there is none of.
    std::fs::write(dir.join("two.weave"), "for i in 1..2 { part side[i] material PLA { b = box(10, 10, h: 4) at {x: 20*i} } }\nfixed side[1].b.bottom\nload 10 N on side[1].b.top toward -z\ncheck stress(side[1]) <= 9 MPa\n").unwrap();
    let (code, _, err) = run(&dir, &["render", "two.weave", "v.png", "--part", "side[1]", "--view", "top"]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = run(&dir, &["render", "two.weave", "v.png", "--part", "sid", "--view", "top"]);
    assert!(code != 0 && err.contains("no part `sid`: there are `side1`, `side2`"), "{err}");
    let (code, out, err) = run(&dir, &["probe", "two.weave", "20,0,2", "0,0,2"]);
    assert!(code == 0 && out.contains("20,0,2: inside side1") && out.contains("0,0,2: empty") && !out.contains("errors"), "{out}{err}");
    // An argument that is not a point is said, not dropped.
    let (code, _, err) = run(&dir, &["probe", "fb.weave", "0,0,2", "crank=90"]);
    assert_eq!(code, 2);
    assert!(err.contains("`crank=90` is not a point") && err.contains("--pose"), "{err}");
    // A pose the loop cannot reach, or a part with no joint.
    let (code, _, err) = run(&dir, &["probe", "fb.weave", "0,0,2", "--pose", "arm=3"]);
    assert_eq!(code, 2);
    assert!(err.contains("`arm` has no joint"), "{err}");
    // build takes no --pose: it says which commands do.
    let (code, out, err) = run(&dir, &["build", "fb.weave", "--pose", "crank=90"]);
    assert_eq!(code, 2, "{out}");
    assert!(err.contains("`ploceus build` does not take --pose: --pose is an option of `ploceus probe` and `ploceus render`"), "{err}");
    // A misspelt option.
    let (code, _, err) = run(&dir, &["build", "fb.weave", "--jsn"]);
    assert_eq!(code, 2);
    assert!(err.contains("did you mean --json?"), "{err}");
    // build --look takes the render options.
    let (code, _, err) = run(&dir, &["build", "fb.weave", "--look", "l.png", "--pose", "crank=30", "--view", "top"]);
    assert_eq!(code, 0, "{err}");
    // `--pose=crank=max` is `--pose crank=max`, and the pose is said in numbers.
    let (code, out, err) = run(&dir, &["probe", "fb.weave", "-14,0,2", "--pose=crank=max"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("posed crank=360; moved with it:"), "{out}");
    // Single-dash options and arguments a command does not take are refused, not ignored.
    let (code, _, err) = run(&dir, &["build", "fb.weave", "-o", "x"]);
    assert_eq!(code, 2);
    assert!(err.contains("`ploceus build` has no option -o") && err.contains("--stl <dir>"), "{err}");
    let (code, _, err) = run(&dir, &["build", "fb.weave", "out.stl"]);
    assert_eq!(code, 2);
    assert!(err.contains("`out.stl` is not an option") && err.contains("--stl <dir>"), "{err}");
    let (code, _, err) = run(&dir, &["render", "fb.weave", "-o", "v.png"]);
    assert_eq!(code, 2);
    assert!(err.contains("second argument"), "{err}");
    let (code, _, err) = run(&dir, &["render", "fb.weave", "a.png", "b.png"]);
    assert_eq!(code, 2);
    assert!(err.contains("`b.png` is not an option") && err.contains("--then"), "{err}");
    // Option values (a negative angle) and `--then` images are not strays.
    let (code, _, err) = run(&dir, &["render", "fb.weave", "a.png", "--azimuth", "-30", "--then", "b.png", "--view", "top"]);
    assert_eq!(code, 0, "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
