//! Faults met in round 18 of the agent runs.
use ploceus_eval::{Model, evaluate};

fn loads_of(src: &str) -> String {
    ploceus_eval::loads::digest_lines(&evaluate(src))
}

fn said<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}

fn fix(src: &str, code: &str) -> String {
    let m = evaluate(src);
    m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code}: {:?}", m.diags)).fix.clone().unwrap_or_default()
}

/// `let n = 2 * 3` was read as 2, and a count worked out from the sizes was refused.
#[test]
fn a_loop_counts_what_its_let_comes_to() {
    let ribs = |lets: &str, count: &str| {
        let m = evaluate(&format!("design t\n{lets}part a material PLA {{\n  b = box(200, 20, h: 5)\n  for k in 1..{count} {{ r[k] = add box(2, 20, h: 2) on b.top at {{x: k * 8 - 90, y: 0}} }}\n}}\n"));
        assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{:?}", m.diags);
        m.parts[0].features.len() - 1
    };
    assert_eq!(ribs("let n = 2 * 3\n", "n"), 6);
    assert_eq!(ribs("param length = 60 in 30..100\nlet n = floor((length - 10) / 8)\n", "n"), 6);
    assert_eq!(ribs("let n = m + 1\nlet m = max(2, ceil(3.2))\n", "n"), 5);
    assert_eq!(ribs("param n = 3 in 1..9\n", "n * 2"), 6);
    // What has a unit is no count.
    assert!(fix("design t\nlet n = 6 mm\npart a material PLA {\n  b = box(20, 20, h: 5)\n  for k in 1..n { r[k] = add box(2, 20, h: 2) on b.top }\n}\n", "E0303").contains("let n = floor("));
}

/// A `let y` of a loop's own took the place of the axis in `print: -y` and `along -y`.
#[test]
fn an_axis_stays_an_axis_beside_a_let_of_its_name() {
    let m = evaluate("design t\nfor i in 1..2 {\n  let y = i * 30\n  part c[i] material PLA print: -y { b = cylinder(d: 8, h: 5) at {x: 0, y: y, z: 0} along -y }\n}\ncheck gap(c[1], c[2]) == 25\n");
    assert!(m.diags.is_empty() && m.checks[0].pass == Some(true), "{:?} {:?}", m.diags, m.checks);
}

/// The design's own functions: called in a text, and said as written in a check.
#[test]
fn own_functions_in_texts_and_checks() {
    let m = evaluate("design t\nlet twice(a) = a * 2 + 1\nlet long(a) = sqrt(a * a + 3 * a + 7) * 2 + a / 3 - 1 + a * a\npart a material PLA {\n  b = box(80, 20, h: 5)\n  t = add text(\"{twice(4.2)}\", size: 10, h: 0.6) on b.top\n}\ncheck long(2) <= 60\n");
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{:?}", m.diags);
    assert_eq!(m.checks[0].text, "long(2) <= 60");
    assert!(m.checks[0].detail.starts_with("long(2) is "), "{}", m.checks[0].detail);
    assert!(ploceus_eval::digest(&m, "", "t").contains("[C0001]"));
}

#[test]
fn errors_name_what_is_meant() {
    assert!(fix("design t\nlet path(a) = a * 2\npart c material PLA { b = sweep(path([0, 0, 0], [0, 0, 10]), d: 5) }\n", "E0560").contains("hides the language's `path`"));
    assert!(fix("design t\npart c material PLA { b = box(round(4.2), 9, h: 5) }\n", "E0316").contains("floor(x + 0.5)"));
    assert!(fix("design t\nlet a = 4\npart c material PLA { b = box(9, 9, h: 5) }\ncheck gap(c, c) <= a mm\n", "E0102").contains("a unit goes right behind a number"));
}

/// Over a slot wider than 25 mm the nut was put on the near side of the fork.
#[test]
fn a_nut_goes_behind_all_its_bolt_passes_through() {
    let m = evaluate("design t\npart fork material PETG {\n  a = box(x: 30, y: 6, z: 30) at {x: 0, y: -30, z: 0}\n  b = add box(x: 30, y: 6, z: 30) at {x: 0, y: 30, z: 0}\n  c = add box(x: 30, y: 66, z: 6) at {x: 0, y: 0, z: 0}\n  hole = cut hole(d: 6.4) through at {x: 0, y: -33, z: 20} along +y\n}\nhardware M6x80 socket head screw x1 at fork.hole nut: lock\n");
    assert!(m.notes.iter().any(|n| n.text.contains("held by a lock nut against `fork`, 66 mm from the face")), "{:?}", m.notes);
}

/// A pin in a blind hole: how much of it stands out.
#[test]
fn a_pin_longer_than_its_hole_is_said_to_stand_out() {
    let m = evaluate("design t\npart body material PETG {\n  block = box(30, 30, h: 40)\n  pin_hole = cut hole(d: 4.1, depth: 12) on block.top\n}\nhardware 4x32 dowel pin x1 at body.pin_hole\n");
    assert!(m.notes.iter().any(|n| n.text.contains("12 mm deep, so 20 mm of its 32 mm stands out")), "{:?}", m.notes);
}

/// A latch's ears and cheeks are no face; a cat's are.
#[test]
fn a_bolted_mechanism_with_ears_is_no_figure() {
    let src = |more: &str| format!("design t\npart housing material PETG {{\n  body = box(40, 30, h: 20)\n  tail = add box(10, 10, h: 6) on body.side(+x)\n  ears = add box(6, 10, h: 6) on body.top at {{x: 10, y: 0}}, {{x: -10, y: 0}}\n  way = cut hole(M3 clearance) through on body.top\n}}\n{more}");
    assert!(said(&evaluate(&src("hardware M3x25 pan screw x1 at housing.way\n")), "W0599").is_empty());
    assert_eq!(said(&evaluate(&src("")), "W0599").len(), 1);
}

/// The room a roll turns in is no hole it bears on, so a way out through its wall is no fault;
/// a window into the bore its pin turns in still is.
#[test]
fn a_room_to_turn_in_may_be_opened() {
    let src = |d: f64| format!("design t\npart roll material PLA {{\n  r = cylinder(d: 40, h: 20) at {{x: 0, y: 0, z: 3}}\n}}\npart case material PETG {{\n  body = cylinder(d: 60, h: 30) at {{x: 0, y: 0, z: 0}}\n  room = cut cylinder(d: {d}, h: 28) at {{x: 0, y: 0, z: 3}}\n  way = cut box(x: 14, y: 8, z: 8) at {{x: 26, y: 0, z: 10}}\n}}\nassembly {{\n  roll on case hinge +z at {{x: 0, y: 0}} range [0, 360]\n}}\n");
    assert!(said(&evaluate(&src(43.0)), "W0731").is_empty());
    assert!(!said(&evaluate(&src(40.4)), "W0731").is_empty());
}

/// Ribs that end level with the rim a lid rests on may rest there too: said where the support is.
#[test]
fn what_ends_level_with_a_support_is_named() {
    let src = |h: f64| format!("design t\npart lid material ABS {{\n  body = box(60, 40, h: 8) at {{x: 0, y: 0, z: 0}}\n  hollow = cut box(56, 36, depth: 6) on body.bottom\n  ribs = add box(56, 2, h: {h}) at {{x: 0, y: 0, z: {}}}\n}}\nrests lid.body.bottom\nload 20 N on lid.body.top toward -z\ncheck deflection(lid) <= 1 mm\n", 6.0 - h);
    assert!(loads_of(&src(6.0)).contains("without `lid.ribs.bottom`, level with it: name what of that rests there too"), "{}", loads_of(&src(6.0)));
    assert!(!loads_of(&src(5.0)).contains("level with it"));
}

/// A folded tray with 68 vent slots had no strength at all: more elements than it was let have.
#[test]
#[ignore = "nightly: ten minutes: hundreds of slots"]
fn a_sheet_with_many_slots_is_solved() {
    let m = evaluate("design t\npart tray material al5052 made: sheet {\n  body = folded_tray(438, 200, h: 37, t: 1.5, r: 2.3) at {x: 0, y: 0, z: 40} along -z\n  mid = cut slot(90, 5) on body.bottom at [for g in -1..1, k in -2..2: {x: g * 104 + k * 11, y: 0}] spin 90 through 5\n  front = cut slot(16, 5) on body.back.side(-y) at [for k in -17..17: {x: k * 11.5, z: 18}] spin 90 through 5\n  rear = cut slot(16, 5) on body.front.side(+y) at [for k in -17..15: {x: k * 11.5, z: 18}] spin 90 through 5\n}\nfixed tray.body.left.side(-x), tray.body.right.side(+x)\nload 30 N on tray.body.bottom toward +z\ncheck deflection(tray) <= 1.5 mm\n");
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    let sag: f64 = m.checks[0].detail.split("is ").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok()).unwrap();
    assert!((0.25..0.45).contains(&sag), "{}", m.checks[0].detail);
}
