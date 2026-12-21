//! The printing warnings' fix lines build: each is taken from the warning, written into the
//! design as it says, and the design built again prints without that problem. A rib brace
//! where a chamfer does not fit (an arm flush with its stem, a sloped arm), a post under an
//! island, ribs splitting a bridge too long, a teardrop for a level hole.

use ploceus_eval::{Model, digest, evaluate};

fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}

/// The warning `code`'s fix, and the line in backticks that follows `after` in it.
fn line_after(m: &Model, src: &str, code: &str, after: &str) -> String {
    let w = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code}: {}", digest(m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    let rest = fix.split(after).nth(1).unwrap_or_else(|| panic!("`{after}` not in the fix: {fix}"));
    rest.split('`').nth(1).unwrap_or_else(|| panic!("no line in {fix}")).to_string()
}

/// `src` with `line` as its part's last line, built: no errors and no `code`.
fn fixed_clean(src: &str, line: &str, code: &str) -> Model {
    let k = src.rfind("}\n").unwrap();
    let fixed = format!("{}  {line}\n{}", &src[..k], &src[k..]);
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(!codes(&m).contains(&code), "{}", digest(&m, &fixed, "t.weave"));
    m
}

#[test]
fn an_arm_flush_with_its_stem_is_braced_by_a_rib_where_no_chamfer_fits() {
    let src = "printer { material: PLA }\npart bracket {\n  stem = box(10, 10, h: 40)\n  arm = add box(30, 10, h: 5) at {x: 15, y: 0, z: 35}\n}\n";
    let m = evaluate(src);
    let line = line_after(&m, src, "W0751", "brace it");
    assert!(line.starts_with("arm_rib = add rib(") && line.contains("between stem.side(+x) and arm.bottom"), "{line}");
    fixed_clean(src, &line, "W0751");
}

#[test]
fn a_sloped_arm_is_braced_by_a_rib() {
    let src = "printer { material: PLA }\npart bracket {\n  stem = box(10, 10, h: 40)\n  arm = add polygon([5, 25], [30, 32], [30, 37], [5, 37], h: 10) at {x: 0, y: 5, z: 0} along -y\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0751").expect("W0751");
    assert!(w.message.contains("overhangs at 74 deg"), "{}", w.message);
    let line = line_after(&m, src, "W0751", "brace it");
    assert!(line.contains("between stem.side(+x) and arm.side(1)"), "{line}");
    fixed_clean(src, &line, "W0751");
}

#[test]
fn an_island_is_held_up_by_a_post() {
    let src = "printer { material: PLA }\npart p print: -z {\n  b = box(40, 40, h: 5)\n  wall = add box(5, 40, h: 30) at {x: -17.5, y: 0, z: 5}\n  shelf = add box(10, 10, h: 3) at {x: 10, y: 0, z: 25}\n}\n";
    let m = evaluate(src);
    let line = line_after(&m, src, "W0750", "post from below");
    assert_eq!(line, "shelf_post = add box(10, 10, h: 20) at {x: 10, y: 0, z: 5}");
    let m = fixed_clean(src, &line, "W0750");
    assert!(!codes(&m).contains(&"W0751"), "{:?}", m.diags);
}

#[test]
fn a_bridge_too_long_is_split_by_ribs() {
    let src = "printer { material: PLA }\npart p {\n  b = box(60, 20, h: 20)\n  tunnel = cut box(40, 30, h: 10) at {x: 0, y: 0, z: 0}\n}\n";
    let m = evaluate(src);
    let line = line_after(&m, src, "W0752", "ribs under it");
    assert!(line.starts_with("tunnel_rib = add box("), "{line}");
    let m = fixed_clean(src, &line, "W0752");
    assert!(!codes(&m).contains(&"W0750") && !codes(&m).contains(&"W0751"), "{:?}", m.diags);
}

#[test]
fn a_level_hole_too_big_to_bridge_takes_a_teardrop() {
    let src = "printer { material: PLA }\npart p {\n  b = box(40, 20, h: 20)\n  h = cut hole(d: 12) on b.side(+y) through\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0753").expect("W0753");
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("add `print: teardrop` to `h = cut hole(…)`"), "{fix}");
    let fixed = src.replace("hole(d: 12)", "hole(d: 12, print: teardrop)");
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(!codes(&m).contains(&"W0753") && !codes(&m).contains(&"W0751"), "{}", digest(&m, &fixed, "t.weave"));
}

#[test]
fn arms_out_both_sides_of_a_stem_take_a_rib_each_side() {
    // A T: the arms run through the stem's top and stick out 26 mm both ways, flush with it.
    // No chamfer fits; one rib under each side, both lines offered and checked together.
    let src = "printer { material: PETG }\npart tee {\n  stem = box(8, 12, h: 50)\n  arms = add box(60, 12, h: 6) at {x: 0, y: 0, z: 44}\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0751").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    let rest = fix.split("brace it").nth(1).unwrap_or_else(|| panic!("{fix}"));
    let lines: Vec<&str> = rest.split('`').skip(1).step_by(2).take(2).collect();
    assert_eq!(lines.len(), 2, "{fix}");
    assert!(lines[0].contains("between stem.side(+x) and arms.bottom") && lines[1].contains("between stem.side(-x) and arms.bottom"), "{fix}");
    assert!(rest.contains("as the part's last lines"), "{fix}");
    let k = src.rfind("}\n").unwrap();
    let fixed = format!("{}  {}\n  {}\n{}", &src[..k], lines[0], lines[1], &src[k..]);
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(!codes(&m).contains(&"W0751") && !codes(&m).contains(&"W0750"), "{}", digest(&m, &fixed, "t.weave"));
}
