//! `check installs_over(cap, cables)`: a part goes on over something already in place, which
//! runs on past what is modelled (no threading over an end). The agent-eval cases it comes
//! from: the nb15 grommet cap with a closed slot, and the nb1 rod bracket whose opening faced
//! the wrong way (agent-eval/FINDINGS.md, "Parts that go on over something in place").

fn check(src: &str, text: &str) -> ploceus_eval::CheckReport {
    let m = ploceus_eval::evaluate(src);
    m.checks.into_iter().find(|c| c.text == text).unwrap_or_else(|| panic!("no check {text}"))
}

const CABLES: &str = "part cables reference {\n  bundle = box(20, 8, h: 80) at {x: 0, y: 0, z: -30}\n}\n";

#[test]
fn a_cap_with_a_closed_slot_cannot_go_on_over_cables_in_place() {
    // The nb15 cap: a 34 x 14 slot in the middle, closed all round.
    let src = format!("part cap material PLA {{\n  plate = cylinder(d: 66, h: 3)\n  slot = cut slot(34, 14, h: 3) on plate.top through\n}}\n{CABLES}check installs_over(cap, cables)\n");
    let c = check(&src, "installs_over(cap, cables)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    // A 20 x 8 bundle: the least it is blocked is its 8 mm thickness, sliding along the slot;
    // too much to flex, so the fix is to open the cap.
    let w = |key: &str| -> f64 { let i = c.detail.find(key).unwrap(); c.detail[..i].rsplit(' ').next().unwrap().parse().unwrap() };
    let (blocked, across) = (w(" mm of the "), w(" mm across `cables`"));
    assert!((7.5..8.3).contains(&blocked) && (blocked - across).abs() < 0.05, "all of it is in the way: {}", c.detail);
    assert!(c.detail.contains("open `cap` to its edge"), "{}", c.detail);
    assert!(c.detail.contains("not threaded over an end"), "{}", c.detail);
    // The same cap without the cables modelled as endless would slide off their end: that is
    // what `assembles` (finite parts) finds, and why this check exists.
    let m = ploceus_eval::evaluate(&format!("part cap material PLA {{\n  plate = cylinder(d: 66, h: 3)\n  slot = cut slot(34, 14, h: 3) on plate.top through\n}}\n{CABLES}check assembles(cap, cables)\n"));
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
}

#[test]
fn a_slot_open_to_the_edge_goes_on_through_its_opening() {
    // The slot runs from the middle out through the rim at +y.
    let src = format!("part cap material PLA {{\n  plate = cylinder(d: 66, h: 3)\n  slot = cut box(24, 40, h: 3) on plate.top at {{y: 15}} through\n}}\n{CABLES}check installs_over(cap, cables)\ncheck installs_over(cap, cables, opening: +y)\ncheck installs_over(cap, cables, opening: -y)\n");
    let c = check(&src, "installs_over(cap, cables)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("opening facing +y") && c.detail.contains("moving +y onto it"), "{}", c.detail);
    assert_eq!(check(&src, "installs_over(cap, cables, opening: +y)").pass, Some(true));
    let c = check(&src, "installs_over(cap, cables, opening: -y)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
}

#[test]
fn a_clip_too_narrow_at_its_mouth_must_flex_by_the_difference() {
    // A C clip round a 4 mm cable lying along x, its mouth 3.4 mm wide facing +z (from the
    // cable's middle up, so the 0.6 mm it is narrower than the cable is all that blocks it).
    let src = "part clip material PLA {\n  ring = cylinder(d: 8, h: 10) at {x: -5, y: 0, z: 5} along +x\n  bore = cut cylinder(d: 4.2, h: 12) at {x: -6, y: 0, z: 5} along +x\n  mouth = cut box(12, 3.4, h: 5) at {x: 0, y: 0, z: 5}\n}\npart cable reference {\n  c = cylinder(d: 4, h: 60) at {x: -30, y: 0, z: 5} along +x\n}\ncheck installs_over(clip, cable)\n";
    let c = check(src, "installs_over(clip, cable)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("facing +z"), "{}", c.detail);
    assert!(c.detail.contains("too narrow") && c.detail.contains("flexes"), "{}", c.detail);
    assert!(c.detail.contains("where 0.5 mm") || c.detail.contains("where 0.6 mm") || c.detail.contains("where 0.7 mm"), "{}", c.detail);
    // Widened to 4.4 mm it goes on freely.
    let c = check(&src.replace("box(12, 3.4, h: 5)", "box(12, 4.4, h: 5)"), "installs_over(clip, cable)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
}

#[test]
fn a_rod_bracket_opening_away_from_the_wall_does_not_let_the_rod_lift_out_upward() {
    // nb1: the wall is z = 0, +y is up; the bracket's ring opens toward +z (out of the wall),
    // the user wanted the rod lifted out from above (+y).
    let src = "part bracket material PLA {\n  plate = box(40, 80, h: 5)\n  arm = add box(16, 20, h: 45) on plate.top\n  ring = add cylinder(d: 42, h: 16) at {x: -8, y: 0, z: 66} along +x\n  bore = cut cylinder(d: 32.6, h: 18) at {x: -9, y: 0, z: 66} along +x\n  opening = cut box(20, 32.6, h: 25) at {x: 0, y: 0, z: 66}\n}\npart rod reference {\n  r = cylinder(d: 32, h: 200) at {x: -100, y: 0, z: 66} along +x\n}\ncheck installs_over(bracket, rod)\ncheck installs_over(bracket, rod, opening: +y)\n";
    let c = check(src, "installs_over(bracket, rod)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("facing +z"), "{}", c.detail);
    let c = check(src, "installs_over(bracket, rod, opening: +y)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
}

#[test]
fn refusals_say_what_to_write() {
    let src = "part cap material PLA {\n  plate = cylinder(d: 66, h: 3)\n}\npart lump reference {\n  b = box(20, 20, h: 20) at {x: 0, y: 0, z: 10}\n}\ncheck installs_over(cap, lump)\ncheck installs_over(cap)\n";
    let c = check(src, "installs_over(cap, lump)");
    assert_eq!(c.pass, None);
    assert!(c.detail.contains("along: z"), "{}", c.detail);
    let c = check(src, "installs_over(cap)");
    assert_eq!(c.pass, None);
    assert!(c.detail.contains("installs_over(cap, cables)"), "{}", c.detail);
}

#[test]
fn a_part_off_to_one_side_is_not_said_to_go_on() {
    // A spare cap modelled 150 mm away slides away from the cables in almost any direction;
    // that says nothing about it going on over them, so the check asks for it to be placed.
    let src = format!("part cap material PLA {{\n  disc = cylinder(d: 64, h: 3) at {{x: 150, z: 25}}\n}}\n{CABLES}check installs_over(cap, cables)\n");
    let c = check(&src, "installs_over(cap, cables)");
    assert_eq!(c.pass, None, "{}", c.detail);
    assert!(c.detail.contains("not round `cables` as modelled") && c.detail.contains("Place `cap` where it sits"), "{}", c.detail);
}
