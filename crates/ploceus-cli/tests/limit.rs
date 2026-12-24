//! A build that comes to its processor-time limit says what it was doing and what it knew,
//! instead of being ended with nothing printed; one that has the time prints what it always did.
#![cfg(unix)]

use std::process::Command;

/// A quick part and a quick check, then a long search: a bent key in a cage with one small hole
/// has thousands of places to be and no way out.
const SLOW: &str = "part tray material PLA {\n  body = box(60, 40, h: 20) at {x: 200}\n}\npart cage material PLA {\n  body = box(80, 80, h: 80)\n  room = cut box(74, 74, h: 74) at {z: 3}\n  eye = cut hole(d: 12) on body.top through 10\n}\npart key material PLA {\n  a = box(30, 6, h: 6) at {z: 20}\n  b = add box(6, 30, h: 6) at {x: 12, y: 12, z: 20}\n  c = add box(6, 6, h: 30) at {x: 12, y: 24, z: 20}\n}\ncheck width(tray) >= 60\ncheck assembles(key, cage, budget: 60 s)\ncheck gap(tray, cage) >= 1\n";

fn build(name: &str, src: &str, limit: &str, extra: &str) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("ploceus-limit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("d.weave"), src).unwrap();
    let line = format!("{limit} exec {extra} \"$0\" build d.weave");
    let out = Command::new("sh").args(["-c", &line, env!("CARGO_BIN_EXE_ploceus")]).current_dir(&dir).env("PLOCEUS_WARM", "off").env("PLOCEUS_NO_HISTORY", "1").output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
}

#[test]
fn a_build_at_its_limit_says_what_it_knew() {
    let (code, out) = build("cpu", SLOW, "ulimit -t 4;", "");
    assert_eq!(code, 124, "{out}");
    assert!(out.starts_with("NOT FINISHED: stopped after ") && out.contains("the limit here is 4 s"), "{out}");
    assert!(out.contains("running when it stopped: ") && out.contains("check: assembles(key, cage, budget: 60 s)"), "{out}");
    assert!(out.contains("`gap(tray, cage) >= 1`") && out.contains("to get further: "), "{out}");
    // The part built and the check run before it are told; it does not read as a whole build.
    assert!(out.contains("part tray (PLA): 60 x 40 x 20 mm") && out.contains("1 check pass"), "{out}");
    assert!(!out.contains("\nend: ") && !out.contains("built in "), "{out}");
}

#[test]
fn a_build_within_its_limit_is_told_as_without_one() {
    let src = "part tray material PLA {\n  body = box(60, 40, h: 20)\n}\ncheck width(tray) >= 60\n";
    let plain = |s: String| s.lines().map(|l| if l.starts_with("built in ") { l.split_once(", ").unwrap().1.to_string() } else { l.to_string() }).collect::<Vec<_>>();
    let (a, free) = build("free", src, "", "");
    let (b, limited) = build("limited", src, "ulimit -t 60;", "");
    assert_eq!((a, b), (0, 0), "{limited}");
    assert_eq!(plain(free), plain(limited));
}
