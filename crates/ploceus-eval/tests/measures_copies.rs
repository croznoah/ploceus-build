//! Measures and hollows of a feature made several times: each copy on its own. Named
//! arguments a measure does not take are refused. Point sets moved and placed.

use ploceus_eval::evaluate;

fn codes(m: &ploceus_eval::Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn msgs(m: &ploceus_eval::Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {} | {}", d.code, d.message, d.fix.clone().unwrap_or_default())).collect()
}
fn check<'a>(m: &'a ploceus_eval::Model, text: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.contains(text)).unwrap_or_else(|| panic!("no check {text}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

/// Three 3 mm slots 15 mm apart (the cable comb of a run): the copies span 33 mm.
const SLOTS: &str = "part p material PETG {\n  base  = box(60, 20, h: 6)\n  slots = cut box(3, 8, h: 8) at {x: -15, y: 0, z: -1}, {x: 0, y: 0, z: -1}, {x: 15, y: 0, z: -1}\n}\n";

#[test]
fn a_size_of_a_feature_made_several_times_is_its_smallest_copy() {
    let m = evaluate(&format!("{SLOTS}check width(p.slots) >= 6.2\ncheck depth(p.slots) == 8\ncheck top(p.slots) == 6\n"));
    let c = check(&m, "width(p.slots) >= 6.2");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("is 3 mm") && c.detail.contains("smallest of 3 copies"), "{}", c.detail);
    assert_eq!(check(&m, "depth(p.slots)").pass, Some(true), "{}", check(&m, "depth(p.slots)").detail);
    let t = check(&m, "top(p.slots)");
    assert_eq!(t.pass, Some(true), "{}", t.detail);
    assert!(t.detail.contains("all 3 copies"), "{}", t.detail);
    // Added copies too: one post, not the row of them.
    let m = evaluate("part a {\n  base = box(80, 20, h: 4)\n  posts = add cylinder(d: 5, h: 10) on base.top at [{x: -30}, {x: 0}, {x: 30}]\n}\ncheck width(a.posts) == 5\n");
    assert_eq!(check(&m, "width(a.posts)").pass, Some(true), "{}", check(&m, "width(a.posts)").detail);
}

#[test]
fn one_copy_is_measured_by_its_number() {
    let m = evaluate(&format!("{SLOTS}check width(p.slots[2]) == 3\ncheck bottom(p.slots[3]) == 0\ncheck width(p.slots[4]) >= 3\ncheck volume(p.slots[1]) >= 1 ml\ncheck volume(p.slots) >= 0.4 ml\n"));
    let c = check(&m, "width(p.slots[2])");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(!c.detail.contains("copies"), "{}", c.detail);
    assert_eq!(check(&m, "bottom(p.slots[3])").pass, Some(true));
    let c = check(&m, "width(p.slots[4])");
    assert_eq!(c.pass, None);
    assert!(c.detail.contains("[1] to [3]"), "{}", c.detail);
    let c = check(&m, "volume(p.slots[1])");
    assert_eq!(c.pass, None);
    assert!(c.detail.contains("`p.slots`") && c.detail.contains("width"), "{}", c.detail);
    let c = check(&m, "volume(p.slots) >=");
    assert!(c.detail.contains("all 3 copies together"), "{}", c.detail);
}

#[test]
fn a_named_argument_a_measure_does_not_take_is_refused() {
    let src = format!("{SLOTS}check top(p.base, bogus: 3) == 6\ncheck width(p.base, psoe: 3) == 60\ncheck min_wall(p, at: 3) >= 1\ncheck top(p.base, pose: \"a=3\") == 6\n");
    let m = evaluate(&src);
    let c = check(&m, "top(p.base, bogus");
    assert_eq!(c.pass, None, "{}", c.detail);
    assert!(c.detail.contains("no `bogus:`") && c.detail.contains("`pose:`"), "{}", c.detail);
    let c = check(&m, "width(p.base, psoe");
    assert_eq!(c.pass, None);
    assert!(c.detail.contains("did you mean `pose:`?"), "{}", c.detail);
    let c = check(&m, "min_wall(p, at");
    assert_eq!(c.pass, None);
    assert!(c.detail.contains("takes no named arguments"), "{}", c.detail);
    // `pose:` is taken and solved: here there is no joint `a` to pose.
    let c = check(&m, "top(p.base, pose");
    assert_eq!(c.pass, None, "{}", c.detail);
    assert!(c.detail.contains("`a` has no joint"), "{}", c.detail);
}

/// Two 9.5 mm blind pockets 32 mm apart on the back of a plate (an owl's keyholes).
const POCKETS: &str = "part plate {\n  body = box(x: 80, y: 10, z: 60) at {x: 0, y: -5, z: 0}\n  pocket = cut cylinder(d: 9.5, h: 6) at [{x: 16, y: 0, z: 30}, {x: -16, y: 0, z: 30}] along -y\n}\n";

#[test]
fn a_hollow_made_several_times_is_listed_per_copy() {
    let m = evaluate(POCKETS);
    let n = m.notes.iter().find(|n| n.starts_with("hollows with nothing")).expect("N0101");
    assert!(n.contains("`plate.pocket` 9.5 x 6 x 9.5 mm x2"), "{n}");
    assert!(!n.contains("41.5"), "{n}");
    // Something in one of them: the other is still empty, by its number.
    let m = evaluate(&format!("{POCKETS}part screw reference {{\n  s = cylinder(d: 4, h: 10) at {{x: 16, y: 3, z: 30}} along -y\n}}\n"));
    let n = m.notes.iter().find(|n| n.starts_with("hollows with nothing")).expect("N0101");
    assert!(n.contains("`plate.pocket` [2] (1 of 2 copies) 9.5 x 6 x 9.5 mm"), "{n}");
}

#[test]
fn a_cut_through_a_plate_is_not_a_cup() {
    // A channel and three slots cut right through a 6 mm plate: no W0546, still untested.
    let src = "part comb material PETG {\n  base  = box(60, 30, h: 6)\n  chan  = cut box(50, 7, h: 8) at {x: 5, y: 5, z: -1}\n  slots = cut cylinder(d: 6.5, h: 8) at {x: -9, y: -4, z: -1}, {x: 0, y: -4, z: -1}, {x: 9, y: -4, z: -1}\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0546"), "{:?}", msgs(&m));
    let n = m.notes.iter().find(|n| n.starts_with("hollows with nothing")).expect("N0101");
    assert!(n.contains("`comb.slots` 6.5 x 6.5 x 6 mm x3"), "{n}");
    // A window through a wall (a dice tower's exit) neither.
    let m = evaluate("part t material PLA {\n  body = box(50, 50, h: 80)\n  bore = cut pocket(inset: 2.5, depth: 77.5) on body.top\n  exit = cut box(45, 4.5, h: 30) at {x: 0, y: -23.75, z: 6}\n}\npart d reference {\n  d = box(16, 16, h: 16) at {x: 0, y: 0, z: 40}\n}\n");
    assert!(!m.diags.iter().any(|d| d.code == "W0546" && d.message.contains("t.exit")), "{:?}", msgs(&m));
}

/// A blind 20 x 10 pocket 6 mm deep in the top of a block.
const CUP: &str = "part p material PETG {\n  base = box(60, 40, h: 10)\n  slot = cut box(20, 10, h: 8) at {x: 0, y: 0, z: 4}\n}\n";

#[test]
fn a_check_true_of_any_size_does_not_count_as_measuring_a_hollow() {
    let m = evaluate(&format!("{CUP}check width(p.slot) >= 0\n"));
    let w = m.diags.iter().find(|d| d.code == "W0546").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(w.message.contains("tests nothing") && !w.message.contains("check check"), "{}", w.message);
    let m = evaluate(&format!("{CUP}check width(p.slot) >= 18\n"));
    assert!(!codes(&m).contains(&"W0546"), "{:?}", msgs(&m));
}

/// Every check a fix line offers, added to the design, passes.
fn offered_checks_pass(src: &str, feat: &str) -> Vec<String> {
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0546" && d.message.contains(feat)).unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    let fix = w.fix.clone().unwrap_or_default();
    let lines: Vec<String> = fix.split('`').skip(1).step_by(2).filter(|s| s.starts_with("check ")).map(str::to_string).collect();
    assert!(!lines.is_empty(), "{fix}");
    for l in &lines {
        let m = evaluate(&format!("{src}{l}\n"));
        let c = m.checks.last().unwrap();
        assert_eq!(c.pass, Some(true), "{l}: {}", c.detail);
    }
    lines
}

#[test]
fn an_untested_hollow_is_offered_checks_it_meets_as_it_is() {
    let lines = offered_checks_pass(CUP, "p.slot");
    assert!(lines.iter().any(|l| l == "check width(p.slot) >= 20"), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("check volume(p.slot) >= 1.2 ml")), "{lines:?}");
    // The dice tower's tray: from the reference die that fits in it, not 30 mm or 350 ml.
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/dice_tower.weave")).unwrap();
    let lines = offered_checks_pass(&src, "tray.well");
    assert!(lines.iter().any(|l| l == "check width(tray.well) >= 22"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains(">= 30") || l.contains("350 ml")), "{lines:?}");
}

#[test]
fn a_grid_of_points_moves_by_a_coordinate() {
    let ext = |m: &ploceus_eval::Model| m.parts[0].features[1].extent.unwrap();
    let base = "part p {\n  base  = box(60, 40, h: 6)\n";
    let m = evaluate(&format!("{base}  holes = cut cylinder(d: 4, h: 8) at grid(3, 2, 10, 10) + {{x: 10, z: -1}}\n}}\n"));
    assert_eq!(m.errors(), 0, "{:?}", msgs(&m));
    let (lo, hi) = ext(&m);
    assert!((lo.x + 2.0).abs() < 1e-6 && (hi.x - 22.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // On a face, and taken away.
    let m = evaluate(&format!("{base}  holes = cut hole(d: 4) on base.top at row(3, 10) - {{y: 5}} through\n}}\n"));
    assert_eq!(m.errors(), 0, "{:?}", msgs(&m));
    let (lo, hi) = ext(&m);
    assert!((lo.y + 7.0).abs() < 1e-6 && (hi.y + 3.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // Its middle put at a point.
    let m = evaluate(&format!("{base}  holes = cut hole(d: 4) on base.top at grid(3, 2, 10, 10, center: {{x: -15}}) through\n}}\n"));
    assert_eq!(m.errors(), 0, "{:?}", msgs(&m));
    let (lo, hi) = ext(&m);
    assert!((lo.x + 27.0).abs() < 1e-6 && (hi.x + 3.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // Measured from a side: the first column 5 mm in.
    let m = evaluate(&format!("{base}  holes = cut hole(d: 4) on base.top at grid(3, 2, 10, 10, from: base.side(-x) - 5) through\n}}\n"));
    assert_eq!(m.errors(), 0, "{:?}", msgs(&m));
    let (lo, hi) = ext(&m);
    assert!((lo.x + 27.0).abs() < 1e-6 && (hi.x + 3.0).abs() < 1e-6 && (lo.y + 7.0).abs() < 1e-6 && (hi.y - 7.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // What cannot be done to points says what can.
    let m = evaluate(&format!("{base}  holes = cut hole(d: 4) on base.top at grid(3, 2, 10, 10) * 2 through\n}}\n"));
    let d = m.diags.iter().find(|d| d.code == "E0318").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("+ {x: 10")), "{:?}", d.fix);
}

#[test]
fn a_cup_with_a_drain_hole_is_still_a_cup() {
    // A planter: a deep well with a small drain hole in the middle of its floor. Through its
    // middle it is open top and bottom, but the floor round the hole holds what goes in.
    let src = "part pot material PETG {\n  body  = box(80, 80, h: 70)\n  well  = cut box(70, 70, h: 70) at {x: 0, y: 0, z: 5}\n  drain = cut cylinder(d: 8, h: 20) at {x: 0, y: 0, z: -5}\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0546" && d.message.contains("pot.well")), "{:?}", msgs(&m));
    // Several pockets, each with its own small hole through the floor: still pockets.
    let src = "part p material PETG {\n  base  = box(90, 40, h: 20)\n  cups  = cut box(24, 24, h: 20) at {x: -28, y: 0, z: 4}, {x: 28, y: 0, z: 4}\n  holes = cut cylinder(d: 3, h: 10) at {x: -28, y: 0, z: -2}, {x: 28, y: 0, z: -2}\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0546" && d.message.contains("p.cups")), "{:?}", msgs(&m));
}

#[test]
fn every_copy_must_pass_and_the_worst_is_shown() {
    // The third slot runs off the edge (2.5 mm wide where it is cut), the third post stands
    // lower: a check passes only if it holds for each copy.
    let src = "part p material PETG {\n  base  = box(60, 20, h: 6)\n  slots = cut box(3, 8, h: 8) at {x: -15, y: 0, z: -1}, {x: 0, y: 0, z: -1}, {x: 29, y: 0, z: -1}\n}\npart a material PETG {\n  base  = box(80, 20, h: 4) at {x: 0, y: 40, z: 0}\n  posts = add cylinder(d: 5, h: 10) at {x: -30, y: 40, z: 4}, {x: 0, y: 40, z: 4}, {x: 30, y: 40, z: 0}\n}\n";
    let m = evaluate(&format!("{src}check width(p.slots) <= 2.8\ncheck width(p.slots) >= 2.4\ncheck width(p.slots) == 3\ncheck top(a.posts) >= 12\ncheck 2.8 >= width(p.slots)\n"));
    let c = check(&m, "width(p.slots) <= 2.8");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("is 3 mm (largest of 3 copies"), "{}", c.detail);
    let c = check(&m, "width(p.slots) >= 2.4");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("is 2.5 mm (smallest of 3 copies, [3]"), "{}", c.detail);
    let c = check(&m, "width(p.slots) == 3");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("copy [3] of 3"), "{}", c.detail);
    let c = check(&m, "top(a.posts) >= 12");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("is 10 mm (lowest of 3 copies, [3]"), "{}", c.detail);
    // The value written first is the same check turned round.
    let c = check(&m, "2.8 >= width(p.slots)");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("largest of 3 copies"), "{}", c.detail);
}

#[test]
fn a_grid_placed_two_ways_at_once_is_refused() {
    let m = evaluate("part p {\n  base  = box(60, 40, h: 6)\n  holes = cut hole(d: 4) on base.top at grid(3, 2, 10, 10, center: {x: 5}, from: base.side(-x) - 5) through\n}\n");
    let d = m.diags.iter().find(|d| d.code == "E0330").unwrap_or_else(|| panic!("{:?}", msgs(&m)));
    assert!(d.fix.is_some(), "{}", d.message);
    let m = evaluate("part p {\n  base  = box(60, 40, h: 6)\n  holes = cut hole(d: 4) on base.top at grid(3, 2, 10, 10, center: 5) through\n}\n");
    assert!(codes(&m).contains(&"E0330"), "{:?}", msgs(&m));
}
