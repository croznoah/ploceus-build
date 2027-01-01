//! `ploceus sweep`: what every check measures at each size, solving nothing nobody asked for.

use std::process::Command;

const ARM: &str = "param t = 4 in 2..8\nparam w = 20 in 10..30\npart arm material PETG {\n  body = box(60, w, h: t)\n  slot = cut box(10, 10, h: 20) at {x: 0, y: 0, z: 1}\n}\nfixed arm.body.side(-x)\nload 5 N on arm.body.side(+x) toward -z\ncheck height(arm) >= 3\ncheck width(arm) == 60\ncheck safety_factor(arm) >= 2\n";

fn sweep(name: &str, more: &[&str]) -> String {
    let dir = std::env::temp_dir().join(format!("ploceus-sweep-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("d.weave"), ARM).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(["sweep", "d.weave"]).args(more).current_dir(&dir).env("PLOCEUS_NO_HISTORY", "1").env("PLOCEUS_SIM_CACHE", dir.join("kept")).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
}

#[test]
fn each_size_says_what_it_measures_and_nothing_is_solved() {
    let o = sweep("sizes", &["--param", "t=2:6:2"]);
    let row = |v: &str| o.lines().find(|l| l.contains(v)).unwrap_or_else(|| panic!("no {v}: {o}"));
    assert!(row("t=2").starts_with("reject") && row("t=2").contains("height(arm) >= 3: 2 mm FAIL"), "{o}");
    assert!(row("t=6").starts_with("pass") && row("t=6").contains("height(arm): 6 mm"), "{o}");
    assert!(o.contains("the same at every size: width(arm): 60 mm"), "{o}");
    assert!(o.contains("no simulated check was solved: `--require \"safety_factor(arm) >= 2\"`") && !o.contains("FEA"), "{o}");
}

#[test]
fn the_ends_of_the_ranges_are_tried_one_by_one_and_together() {
    let o = sweep("ends", &[]);
    assert!(o.contains("t = 2:\n  FAIL height(arm) >= 3") && o.contains("still right at t = 3"), "{o}");
    // (A slot of 10 leaves two pieces of an arm 10 wide.)
    assert!(o.contains("w = 10:"), "{o}");
    assert!(o.contains("end: 4 builds") && o.contains("every param at its smallest (t = 2, w = 10) at once") && o.contains("every param at its largest (t = 8, w = 30) at once: nothing new is wrong"), "{o}");
}

#[test]
fn a_check_that_fails_already_is_told_again_where_it_gets_much_worse() {
    let dir = std::env::temp_dir().join(format!("ploceus-sweep-worse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("d.weave"), "param t = 3 in 1..4\npart a material PETG {\n  body = box(40, 20, h: t)\n}\ncheck height(a) >= 3.5\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(["sweep", "d.weave"]).current_dir(&dir).env("PLOCEUS_NO_HISTORY", "1").output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let o = String::from_utf8_lossy(&out.stdout);
    assert!(o.contains("already wrong as written") && o.contains("t = 1:\n  FAIL height(a) >= 3.5"), "{o}");
}

/// With simulation switched off nothing is solved and nothing is made up: `test` says so at once,
/// and what needs a solve is refused with the reason.
#[test]
fn simulation_switched_off_is_told_as_that() {
    let dir = std::env::temp_dir().join(format!("ploceus-sweep-off-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("d.weave"), ARM).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(args).current_dir(&dir).env("PLOCEUS_NO_HISTORY", "1").env("PLOCEUS_WARM", "off").env("PLOCEUS_SIMULATION", "off").env("PLOCEUS_SIM_CACHE", dir.join("kept")).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
    };
    let (ok, o) = run(&["test", "d.weave"]);
    assert!(ok && o.contains("not solved  safety_factor(arm) >= 2") && o.contains("2 pass, 0 FAIL, 1 not solved: simulation is switched off") && !o.contains("FEA"), "{o}");
    let (ok, o) = run(&["optimize", "d.weave", "--vary", "t", "--minimize", "volume", "--require", "checks"]);
    assert!(!ok && o.contains("simulation is switched off"), "{o}");
    let (ok, o) = run(&["sweep", "d.weave", "--param", "t=3:5:1"]);
    assert!(ok && o.contains("height(arm): 5 mm"), "{o}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--set` gives a text param its text, as it gives a number its value.
#[test]
fn a_text_param_is_set_by_its_text() {
    let dir = std::env::temp_dir().join(format!("ploceus-set-text-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("d.weave"), "param word = \"DAIRY\" in [\"DAIRY\", \"EGGS\"]\npart tag material PLA {\n  body = box(80, 20, h: 5)\n  t = cut text(word, size: 8, depth: 0.6) on body.top\n}\n").unwrap();
    let built = |v: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(["build", "d.weave", "--set", v]).current_dir(&dir).env("PLOCEUS_NO_HISTORY", "1").output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    let (one, two, no) = (built("word=EGGS"), built("word=\"EGGS\""), built("word=SOAP"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(one.contains("EGGS") && one.contains("0 errors"), "{one}");
    assert!(two.contains("EGGS") && two.contains("0 errors"), "{two}");
    assert!(no.contains("E0401") && no.contains("SOAP"), "{no}");
}

/// A slot moved along inside its part changes neither the volume nor the box: the part changes all the same.
#[test]
fn a_param_that_moves_a_slot_changes_the_part() {
    let dir = std::env::temp_dir().join(format!("ploceus-sweep-moved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("d.weave"), "param up = 10 in 8..12\nparam idle = 3 in 2..4\npart a material PETG {\n  body = polygon([0, 0], [20, 0], [20, up], [5, up], [5, up + 4], [20, up + 4], [20, 30], [0, 30], h: 10)\n}\ncheck height(a) >= idle\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(["sweep", "d.weave"]).current_dir(&dir).env("PLOCEUS_NO_HISTORY", "1").output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let o = String::from_utf8_lossy(&out.stdout);
    assert!(o.contains("no part changes with `idle`") && !o.contains("`up`:"), "{o}");
}
