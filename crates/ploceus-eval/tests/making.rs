//! How a part is made: what a shop would send it back for.

use ploceus_eval::Model;
use ploceus_eval::making::Making;

fn build(src: &str) -> Model {
    let m = ploceus_eval::evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    m
}

/// The codes warned of, once each, in order.
fn codes(m: &Model) -> Vec<&'static str> {
    let mut c: Vec<_> = m.diags.iter().filter(|d| d.code.starts_with("W076") || d.code.starts_with("W077")).map(|d| d.code).collect();
    c.sort();
    c.dedup();
    c
}

fn only(m: &Model) -> &Making {
    assert_eq!(m.makings.len(), 1);
    &m.makings[0]
}

#[test]
fn a_pocket_with_sharp_corners_cannot_be_milled_and_a_rounded_one_can() {
    let block = |cut: &str| build(&format!("part b material al6061 made: machined {{\n  s = box(80, 50, h: 30)\n  p = {cut} on s.top\n}}\ncheck makeable(b)\ncheck setups(b) <= 2\n"));
    let m = block("cut box(40, 20, depth: 20)");
    assert_eq!(codes(&m), ["W0760"]);
    assert!(only(&m).found[0].says.contains("4 sharp inside corners"), "{:?}", only(&m).found);
    assert_eq!((m.checks[0].pass, m.checks[1].pass), (Some(false), Some(true)));
    let m = block("cut rounded_box(40, 20, r: 5, depth: 20)");
    assert_eq!(codes(&m), [""; 0]);
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    // The cutter that fits it is too long for how thin it is.
    let m = block("cut rounded_box(40, 20, r: 2, depth: 20)");
    assert_eq!(codes(&m), ["W0761"]);
}

#[test]
fn a_step_is_not_a_sharp_corner() {
    // Open to two sides, a flat-ended cutter leaves it.
    let m = build("part b material steel made: machined {\n  s = box(40, 40, h: 30)\n  p = cut box(20, 40, depth: 10) on s.top at {x: 10, y: 0}\n}\n");
    assert_eq!(codes(&m), [""; 0], "{:?}", m.diags);
}

#[test]
fn what_no_cutter_reaches_is_found() {
    let m = build("part b material al6061 made: machined {\n  s = box(40, 40, h: 30)\n  c = cut box(20, 20, h: 20) at {x: 0, y: 0, z: 5}\n}\n");
    assert_eq!(codes(&m), ["W0762"]);
    // Nor down a slot ten times as deep as it is wide.
    let m = build("part b material al6061 made: machined {\n  s = box(60, 40, h: 30)\n  c = cut box(60, 2, depth: 20) on s.top\n}\n");
    assert_eq!(codes(&m), ["W0762"]);
}

#[test]
fn holes_and_walls_a_shop_would_send_back() {
    let m = build("part b material al6061 made: machined {\n  s = box(40, 40, h: 30)\n  h = cut hole(d: 2) on s.top through\n}\n");
    assert_eq!(codes(&m), ["W0763"]);
    let m = build("part b material al6061 made: machined {\n  s = rounded_box(40, 40, r: 8, h: 20)\n  h = shell s.top 0.5\n}\n");
    assert!(codes(&m).contains(&"W0764"), "{:?}", codes(&m));
}

#[test]
fn a_bend_is_held_to_what_its_metal_takes() {
    let strap = |mat: &str, r: f64| build(&format!("part s material {mat} made: sheet {{\n  b = box(80, 20, h: 2)\n  c = bend(90 deg, toward: +z, r: {r}, at: 10)\n}}\n"));
    // 5052 bends round 3 mm; 6061-T6 cracks there.
    let m = strap("al5052", 3.0);
    assert_eq!(codes(&m), [""; 0], "{:?}", m.diags);
    assert_eq!(only(&m).takes, "2 mm sheet, 1 bend");
    let m = strap("al6061", 3.0);
    assert_eq!(codes(&m), ["W0766"]);
    assert_eq!(codes(&strap("al6061", 5.0)), [""; 0]);
}

#[test]
fn sheet_is_one_thickness_with_room_round_its_bends() {
    let m = build("part s material al5052 made: sheet {\n  b = box(80, 20, h: 2)\n  h = cut hole(d: 4) on b.top at {x: 5, y: 0} through\n  c = bend(90 deg, toward: +z, r: 3, at: 10)\n}\n");
    assert_eq!(codes(&m), ["W0767"], "{:?}", m.diags);
    let m = build("part s material al5052 made: sheet {\n  b = box(80, 40, h: 2)\n  p = add cylinder(d: 20, h: 8) on b.top\n}\n");
    assert_eq!(codes(&m), ["W0765"], "{:?}", m.diags);
    let m = build("part s material steel made: sheet {\n  b = box(30, 30, h: 30)\n  h = cut hole(d: 10, depth: 12) on b.top\n}\n");
    assert!(codes(&m).contains(&"W0765"), "{:?}", m.diags);
}

#[test]
fn flat_parts_are_cut_straight_through() {
    let m = build("part p material plywood made: cut {\n  s = box(80, 60, h: 6)\n  h = cut hole(d: 10) on s.top through\n}\ncheck makeable(p)\n");
    assert_eq!(codes(&m), [""; 0], "{:?}", m.diags);
    assert_eq!(m.checks[0].pass, Some(true));
    let m = build("part p material plywood made: cut {\n  s = box(80, 60, h: 6)\n  h = cut hole(d: 10, depth: 3) on s.top\n  k = cut hole(d: 2) on s.top at {x: 20, y: 0} through\n}\n");
    assert_eq!(codes(&m), ["W0768", "W0769"]);
}

#[test]
fn a_mould_opens_and_lets_go() {
    let m = build("part c material mouldedabs made: moulded {\n  b = box(60, 40, h: 25)\n  s = shell b.top 2\n  h = cut hole(d: 6) on b.side(+x) through\n}\n");
    assert_eq!(codes(&m), ["W0770", "W0772"]);
    let m = build("part c material mouldedabs made: moulded {\n  b = box(60, 40, h: 25) draft 2\n  s = shell b.bottom 2\n}\ncheck makeable(c)\n");
    assert_eq!(codes(&m), [""; 0], "{:?}", m.diags);
    assert_eq!(m.checks[0].pass, Some(true));
    // A solid lump sinks as it cools.
    let m = build("part c material pp made: moulded {\n  b = box(30, 30, h: 20) draft 2\n}\n");
    assert_eq!(codes(&m), ["W0771"], "{:?}", m.diags);
}

#[test]
fn a_part_that_does_not_say_how_gets_a_note_and_a_printed_one_neither() {
    let m = build("part b material al6061 {\n  s = box(80, 50, h: 30)\n  p = cut box(40, 20, depth: 20) on s.top\n}\n");
    assert_eq!(codes(&m), [""; 0]);
    let n = m.notes.iter().find(|n| n.text.starts_with("making:")).expect("a note");
    assert!(n.text.contains("sharp inside corners") && n.text.contains("made: machined"), "{}", n.text);
    let m = build("part b material PLA {\n  s = box(80, 50, h: 30)\n  p = cut box(40, 20, depth: 20) on s.top\n}\n");
    assert!(m.makings.is_empty() && !m.notes.iter().any(|n| n.text.starts_with("making:")));
}
