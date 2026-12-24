//! What the designs of round 12 wanted to write and could not, or got a wrong answer for.

use ploceus_eval::{Model, digest, evaluate, evaluate_in};
use std::path::PathBuf;

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    m
}

fn volume(m: &Model, i: usize) -> f64 {
    ploceus_kernel::tessellate(m.parts[i].body.as_ref().unwrap(), &Default::default()).volume()
}

#[test]
fn texts_hold_sums_and_lists_leave_some_out() {
    let m = built("part p material PLA {\n  body = box(100, 60, 4)\n  for i in 0..2: n[i] = cut text(\"{i * 5}\", size: 8, depth: 0.6) on body.top at {x: -30 + i*30, y: 20}\n  h = cut hole(d: 3) on body.top at [for i in 0..5 if i % 3 != 2: {x: -40 + i*15, y: 0}] through\n  for i in 0..8 if i % 2 == 0 { t[i] = cut box(2, 2, h: 1) on body.top at {x: -40 + i*10, y: -20} }\n}\n");
    let said: Vec<&str> = m.parts[0].features.iter().map(|f| f.summary.as_str()).collect();
    assert!(said.iter().any(|s| s.contains("text \"10\"")), "{said:?}");
    assert!(said.iter().any(|s| s.contains("x4")), "{said:?}");
    assert_eq!(m.parts[0].features.iter().filter(|f| f.name.starts_with('t')).count(), 5);
}

#[test]
fn a_hardware_count_comes_from_a_param() {
    let src = "param n = 5 in 2..8\npart q material PLA {\n  body = box(100, 60, 4)\n  s = cut hole(M3 clearance) on body.top at row(n, 15) through\n}\nhardware M3x12 socket head x{n} at q.s\nhardware M3 washer x{2 * n}\n";
    let m = built(src);
    let r = digest(&m, src, "t.weave");
    assert!(r.contains("5x M3x12 socket head") && r.contains("10x M3 washer") && !r.contains("W0580"), "{r}");
    let m = evaluate(&src.replace("{n}", "{n / 2}"));
    assert!(m.diags.iter().any(|d| d.code == "E0328" && d.message.contains("2.5")), "{:?}", m.diags);
}

#[test]
fn a_pattern_stands_at_a_height() {
    let m = built("part p material PLA {\n  body = box(40, 40, 4)\n  pegs = add cylinder(d: 4, h: 6) at circle(4, d: 20, z: 3)\n}\n");
    let pi = std::f64::consts::PI;
    assert!((volume(&m, 0) - 40.0 * 40.0 * 4.0 - 4.0 * pi * 4.0 * 5.0).abs() < 3.0, "{}", volume(&m, 0));
}

#[test]
fn a_file_is_turned_over_with_its_joints() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("round_twelve_turned");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("grip.weave"), "part body material PLA { b = box(40, 20, 10) }\npart knob material PLA { b = cylinder(d: 6, h: 4) at {x: -10, y: 0, z: 11} }\nassembly { knob hinge +z at {x: -10, y: 0} range [0, 90] on body }\n").unwrap();
    std::fs::write(dir.join("two.weave"), "include \"grip.weave\" as up at {z: 50}\ninclude \"grip.weave\" as low at {z: -50} along -z\n").unwrap();
    // (And both once more, by a file that includes them.)
    for (src, y) in [(std::fs::read_to_string(dir.join("two.weave")).unwrap(), 0.0), ("include \"two.weave\" at {y: 200}\n".to_string(), 200.0)] {
        let m = evaluate_in(&src, Some(&dir));
        assert_eq!(m.diags.len(), 0, "{}", digest(&m, &src, "t.weave"));
        let (lo, hi) = m.parts.iter().find(|p| p.name == "low_knob").unwrap().body.as_ref().unwrap().bounds().unwrap();
        assert!((lo.z + 65.0).abs() < 1e-6 && (hi.z + 61.0).abs() < 1e-6 && (hi.y - y - 3.0).abs() < 1e-6, "{lo:?} {hi:?}");
        let j = m.joints.iter().find(|j| j.part == "low_knob").unwrap();
        assert!((j.axis.z + 1.0).abs() < 1e-9 && (j.point.x + 10.0).abs() < 1e-9 && (j.point.y - y).abs() < 1e-9, "{:?} {:?}", j.axis, j.point);
    }
}

#[test]
fn a_bore_that_a_grub_screw_enters_takes_a_fit() {
    let src = "part p material al6061 made: machined {\n  body = box(60, 20, 20)\n  rods = cut cylinder(d: 8, h: 20) at [{x: -20, y: -10, z: 10}, {x: 20, y: -10, z: 10}] along +y\n  grubs = cut hole(M4 tap, depth: 8) on body.top at [{x: -20, y: 0}, {x: 20, y: 0}]\n}\ndatum A p.body.bottom\ntolerance p.rods H7\ntolerance p.rods position 0.05 to A\n";
    let m = built(src);
    assert!(digest(&m, src, "t.weave").contains("8 to 8.015 mm"));
    // A rounded corner is still no bore.
    let m = evaluate("part p material al6061 {\n  body = box(60, 20, 20)\n  r = fillet body.side(+x).edges 3\n}\ntolerance p.r H7\n");
    assert!(m.diags.iter().any(|d| d.code == "E0646"), "{:?}", m.diags);
}

#[test]
fn a_ratio_takes_a_name_that_is_also_a_clause() {
    let m = built("let lead = 8\npart a material PLA { b = cylinder(d: 6, h: 4) }\npart c material PLA { b = box(5, 5, 5) at {x: 30} }\nassembly {\n  a hinge +z range [0, 720]\n  c slide +x range [0, 16] follows a ratio lead / 360\n}\n");
    let r = m.joints.iter().find(|j| j.part == "c").unwrap().follows.clone().unwrap().1;
    assert!((r - 8.0 / 360.0).abs() < 1e-12, "{r}");
}

fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}

fn note<'a>(m: &'a Model, code: &str) -> Option<&'a str> {
    m.notes.iter().find(|n| n.code == code).map(|n| n.text.as_str())
}

#[test]
fn a_hollow_that_opens_down_is_not_said_to_open_up() {
    let src = |on: &str| format!("part p material PLA {{\n  body = cylinder(d: 40, h: 30)\n  room = cut cylinder(d: 12, h: 16) {on}\n}}\n");
    assert!(note(&built(&src("at {x: 0, y: 0, z: 0}")), "N0101").is_none());
    assert!(note(&built(&src("at {x: 0, y: 0, z: 14}")), "N0101").is_some_and(|n| n.contains("p.room")));
}

#[test]
fn screws_go_through_what_is_clamped_there_and_into_the_nuts_listed() {
    let src = "part duct material PLA {\n  body = box(50, 50, 6)\n  holes = cut hole(M4 clearance) on body.top at corners(32, 32) through\n}\npart fan reference {\n  body = box(40, 40, 10) on duct.body.top\n  waist = cut tube(od: 60, id: 36, h: 6) at {x: 0, y: 0, z: 8}\n  holes = cut hole(d: 4.3) on body.top at corners(32, 32) through\n}\n";
    let nuts = format!("{src}hardware M4 nut x4\n");
    let m = built(&nuts);
    let n = m.notes.iter().find(|n| n.code == "N0200" && n.text.contains("duct.holes")).map(|n| n.text.clone()).unwrap_or_default();
    assert!(!n.contains("drive them before") && !n.contains("into nothing"), "{n}");
}

#[test]
fn a_spring_beside_a_wall_does_not_hide_the_wall() {
    let src = "part jaw material PLA { b = box(10, 10, 10) }\npart spring material TPU soft { b = box(3, 4, 4) at {x: 7, y: 0, z: 3} }\npart wall material PLA { b = box(4, 30, 10) at {x: 12, y: 0} }\nassembly { jaw slide +x range [0, 8] }\n";
    let m = evaluate(src);
    let d: Vec<&str> = m.diags.iter().filter(|d| d.code == "W0570").map(|d| d.message.as_str()).collect();
    assert!(d.len() == 1 && d[0].starts_with("`jaw` runs into `wall`") && !d[0].contains("spring"), "{d:?}");
    assert!(note(&m, "N0593").is_some_and(|n| n.contains("runs into `spring`") && !n.contains("wall")), "{:?}", note(&m, "N0593"));
}

#[test]
fn a_chamfer_that_meets_the_holes_says_how_to_take_the_outline_alone() {
    let m = evaluate("part p material PLA {\n  body = box(60, 40, 10)\n  holes = cut hole(d: 5) on body.top at row(3, 15) through\n  lead = chamfer edges(body.top, holes) 0.8\n  round = chamfer body.top.edges 1.2\n}\n");
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(d.fix.as_ref().is_some_and(|f| f.contains("`chamfer edges(body.top, body) 1.2`")), "{:?}", d.fix);
}

#[test]
fn a_chain_printed_in_place_is_told_once() {
    let link = "part link[i] material PLA print: -z {\n    body = cylinder(d: 14, h: 8) at {x: i * 13, y: 0, z: 0}\n    front = cut cylinder(d: 15, h: 8) at {x: i * 13 + 13, y: 0, z: 0}\n    neck = add box(9, 3, 8) at {x: i * 13 + 6, y: 0, z: 0}\n    knob = add revolve(polygon([0, 0], [2.4, 0], [2.4, 2], [3.2, 4], [2.4, 6], [2.4, 8], [0, 8])) at {x: i * 13 + 13, y: 0, z: 0}\n    room = cut revolve(polygon([0, 0], [2.85, 0], [2.85, 2], [3.65, 4], [2.85, 6], [2.85, 8], [0, 8])) at {x: i * 13, y: 0, z: 0}\n    way = cut box(6, 5, 8) at {x: i * 13 - 5, y: 0, z: 0}\n  }";
    let src = format!("for i in 1..7 {{\n  {link}\n}}\nassembly {{\n  for i in 2..7 {{ link[i] hinge +z at {{x: i * 13, y: 0}} on link[i - 1] range [-80, 80] }}\n}}\n");
    let m = evaluate(&src);
    let told: Vec<&str> = m.notes.iter().filter(|n| n.code == "N0302").map(|n| n.text.as_str()).collect();
    assert!(told.len() == 1 && told[0].contains("The same, each at its own place: `link3`"), "{told:?} {:?}", m.diags);
    assert!(note(&m, "N0313").is_some_and(|n| n.contains("all 6 joints")), "{:?}", m.notes);
}

#[test]
fn an_eye_is_no_face_and_a_table_of_bars_does_not_roll() {
    let m = evaluate("part clevis material PLA {\n  body = box(30, 12, 12)\n  eye = cut hole(d: 6) on body.side(-y) through\n  tooth = add box(4, 12, 3) on body.top\n}\npart rods material PLA { bar = cylinder(d: 6, h: 40) at [{x: 30, y: -20, z: 3}, {x: 45, y: -20, z: 3}] along +y }\n");
    assert!(!codes(&m).iter().any(|c| ["W0599", "W0552"].contains(c)), "{:?}", m.diags);
}
