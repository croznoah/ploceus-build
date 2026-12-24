//! Mechanisms as an agent writes and reads them: loop-closing lines are not joint cycles, a
//! line joining a part to one that does not move says to delete it, measures read at a pose
//! (closed loops solved), endless references for `assembles`, where a snap hook catches, and
//! contacts named by the features that make them.

use ploceus_eval::{Model, evaluate};
use std::time::Duration;

fn msgs(m: &Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {} | {}", d.code, d.message, d.fix.clone().unwrap_or_default())).collect()
}
fn diag<'a>(m: &'a Model, code: &str) -> &'a ploceus_lang::Diag {
    m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code} in {:#?}", msgs(m)))
}
fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check `{start}` in {:#?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}
/// The number after `key` in `s`.
fn num_after(s: &str, key: &str) -> f64 {
    let i = s.find(key).unwrap_or_else(|| panic!("no `{key}` in {s}")) + key.len();
    s[i..].split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).find(|w| !w.is_empty()).unwrap().parse().unwrap()
}
/// The build with every fix line tried, as the CLI does.
fn verified(src: &str) -> Model {
    let mut m = evaluate(src);
    ploceus_eval::fixes::verify(&mut m, src, None, Duration::from_secs(20));
    m
}

/// Pivots (0, 0) and (40, 0); crank 15 up to (0, 15), coupler to (40, 35), rocker 35.
fn four_bar(lines: &str, extra: &str) -> String {
    format!(
        "part base material PLA {{\n  plate = box(70, 20, h: 3) at {{x: 20, y: -14, z: -3}}\n}}\npart crank material PLA {{\n  arm = box(6, 21, h: 4) at {{x: 0, y: 7.5, z: 0}}\n}}\npart rocker material PLA {{\n  arm = box(6, 41, h: 4) at {{x: 40, y: 17.5, z: 0}}\n}}\npart coupler material PLA {{\n  bar = polygon([-3, 13], [3, 12], [43, 32], [37, 38], h: 4) at {{z: 4}}\n}}\nassembly {{\n{lines}}}\n{extra}"
    )
}
const TREE: &str = "  crank hinge +z at {x: 0, y: 0} range [0, 360]\n  coupler hinge +z at {x: 0, y: 15} on crank\n  rocker hinge +z at {x: 40, y: 0}\n  coupler hinge +z at {x: 40, y: 35} on rocker\n";

// ------------------------------------------------------------------ (a) cycles, (b) with

#[test]
fn a_second_line_that_closes_a_loop_through_on_is_not_a_cycle() {
    // The loop closed back to the crank's own chain: crank -> coupler -> rocker, then the
    // crank's second line on the rocker (as the eval's scissor lift wrote it).
    let lines = "  crank hinge +z at {x: 0, y: 0} range [0, 60]\n  coupler hinge +z at {x: 0, y: 15} on crank\n  rocker hinge +z at {x: 40, y: 35} on coupler\n  crank hinge +z at {x: 40, y: 0} on rocker\n";
    let m = evaluate(&four_bar(lines, ""));
    assert!(!m.diags.iter().any(|d| d.code == "E0575"), "{:#?}", msgs(&m));
    let n = m.notes.iter().find(|n| n.starts_with("mechanism: closed loop")).unwrap_or_else(|| panic!("{:#?}", m.notes));
    assert!(n.contains("joining `crank` to `rocker`"), "{n}");
    // A second line `on` a part that does not move pins it to the frame, as the docs say.
    let m = evaluate(&four_bar(&TREE.replace("rocker hinge +z at {x: 40, y: 0}\n", "rocker hinge +z at {x: 40, y: 0}\n  rocker hinge +z at {x: 40, y: 0} on base\n"), ""));
    assert!(!m.diags.iter().any(|d| d.code == "E0576"), "{:#?}", msgs(&m));
}

#[test]
fn a_cycle_of_first_lines_names_the_chain_at_its_line_with_a_fix_that_builds() {
    let lines = "  crank hinge +z at {x: 0, y: 0} range [0, 60] on rocker\n  coupler hinge +z at {x: 0, y: 15} on crank\n  rocker hinge +z at {x: 40, y: 0} on coupler\n";
    let src = four_bar(lines, "");
    let m = verified(&src);
    let d = diag(&m, "E0575");
    assert!(d.message.contains("`rocker` -> `coupler` -> `crank` -> `rocker`"), "{}", d.message);
    // At the line that closes it (the last of the cycle in the file), not at 1:1.
    assert_eq!(&src[d.span.start as usize..d.span.end as usize], "rocker hinge +z at {x: 40, y: 0} on coupler");
    let fix = d.fix.clone().unwrap();
    assert!(fix.starts_with("drop `on coupler` (tried: it builds)"), "{fix}");
}

#[test]
fn a_two_part_cycle_and_a_part_on_itself_get_fixes_that_do_not_repeat_the_line() {
    // Each mounted on the other, and one on itself: the fix does not offer the same line back.
    let lines = "  crank hinge +z at {x: 0, y: 0} range [0, 60] on coupler\n  coupler hinge +z at {x: 0, y: 15} on crank\n  rocker hinge +z at {x: 40, y: 0} on rocker\n";
    let src = four_bar(lines, "");
    let m = verified(&src);
    let e: Vec<&ploceus_lang::Diag> = m.diags.iter().filter(|d| d.code == "E0575").collect();
    assert_eq!(e.len(), 2, "{:#?}", msgs(&m));
    for d in e {
        let line = &src[d.span.start as usize..d.span.end as usize];
        let fix = d.fix.clone().unwrap();
        assert!(fix.starts_with("drop `on ") && fix.contains("(tried: it builds)"), "{fix}");
        assert!(!fix.contains(line) && !fix.contains("{…}"), "{line}: {fix}");
        if line.starts_with("rocker") {
            assert!(d.message.contains("`rocker` is mounted `on` itself"), "{}", d.message);
        } else {
            assert!(d.message.contains("`coupler` -> `crank` -> `coupler`"), "{}", d.message);
            assert!(fix.contains("write its frame line (no `on`) first"), "{fix}");
        }
    }
}

#[test]
fn a_part_with_a_part_that_does_not_move_is_told_to_delete_the_line() {
    let src = four_bar(TREE, "part pin material PLA {\n  b = cylinder(d: 3, h: 5) at {x: 20, y: -14, z: 0}\n}\nassembly {\n  pin     with base\n}\n");
    let m = verified(&src);
    let d = diag(&m, "E0576");
    let fix = d.fix.clone().unwrap();
    assert!(fix.starts_with("delete this line: `pin with base` (tried: it builds)"), "{fix}");
    // Making the frame move is the second choice, only if it is meant to.
    assert!(fix.contains("only if `base` is meant to move"), "{fix}");
    // A tree line `on` a part that does not move turns on the frame there, as without the words.
    let m = evaluate(&four_bar(&TREE.replace("rocker hinge +z at {x: 40, y: 0}\n", "rocker hinge +z at {x: 40, y: 0} on base\n"), ""));
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    let m = evaluate(&four_bar(&TREE.replace("rocker hinge +z at {x: 40, y: 0}\n", "rocker hinge +z at {x: 40, y: 0} on bsae\n"), ""));
    assert!(diag(&m, "E0570").message.contains("no part `bsae`"));
}

// ------------------------------------------------------------------ (c) measures at a pose

#[test]
fn a_closed_loop_is_solved_where_its_driver_is_put() {
    let m = evaluate(&four_bar(TREE, ""));
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    for crank in [30.0, 60.0, 135.0, 250.0] {
        let v = ploceus_eval::loops::solve_at(&m, "crank", crank).unwrap();
        assert_eq!(v["crank"], crank);
        // The closing pin, carried by the coupler and by the rocker, is in one place.
        let vals: std::collections::HashMap<&str, f64> = v.iter().map(|(k, x)| (k.as_str(), *x)).collect();
        let pin = ploceus_geom::v3(40.0, 35.0, 0.0);
        let by_coupler = ploceus_eval::motion::world_pose(&m.joints, "coupler", &vals).to_world(pin);
        let by_rocker = ploceus_eval::motion::world_pose(&m.joints, "rocker", &vals).to_world(pin);
        assert!((by_coupler - by_rocker).length() < 1e-4, "crank {crank}: {by_coupler:?} vs {by_rocker:?} ({v:?})");
        // And the crank pin where the crank put it.
        let a = ploceus_eval::motion::world_pose(&m.joints, "coupler", &vals).to_world(ploceus_geom::v3(0.0, 15.0, 0.0));
        let t = (90.0 + crank).to_radians();
        assert!((a - ploceus_geom::v3(15.0 * t.cos(), 15.0 * t.sin(), 0.0)).length() < 1e-4, "{a:?}");
    }
}

#[test]
fn measures_take_a_pose_and_solve_the_loop() {
    let extra = "check top(coupler, pose: \"crank=90\") <= 8\ncheck width(rocker, pose: \"crank=max\") >= 1\ncheck gap(coupler, base, pose: \"crank=45\") >= 0\ncheck bottom(coupler.bar, pose: \"crank=45\", bogus: 3) >= 0\ncheck top(coupler, pose: \"crank=30, rocker=10\") >= 0\ncheck top(coupler.bar) == 8\n";
    let m = evaluate(&four_bar(TREE, extra));
    let c = check(&m, "top(coupler, pose: \"crank=90\")");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("posed crank=90, ") && c.detail.contains("rocker="), "{}", c.detail);
    // Planar: the coupler stays at its height; its x extent moved.
    assert!((num_after(&c.detail, "top is ") - 8.0).abs() < 1e-6, "{}", c.detail);
    let w = check(&m, "width(rocker");
    assert!(w.pass == Some(true) && w.detail.contains("crank=360"), "{}", w.detail);
    assert!(check(&m, "gap(coupler, base").pass.is_some());
    // Arguments a measure does not take are refused, not ignored.
    let b = check(&m, "bottom(coupler.bar");
    assert!(b.pass.is_none() && b.detail.contains("no `bogus:`"), "{}", b.detail);
    // Two values on one loop that disagree: says what the loop gives.
    let t = check(&m, "top(coupler, pose: \"crank=30, rocker=10\")");
    assert!(t.pass.is_none() && t.detail.contains("puts `rocker` at"), "{}", t.detail);
    assert_eq!(check(&m, "top(coupler.bar) == 8").pass, Some(true));
}

#[test]
fn a_posed_measure_reads_where_a_plain_joint_puts_the_part() {
    let src = "part box material PLA {\n  b = box(40, 30, h: 20)\n}\npart lid material PLA {\n  p = box(40, 30, h: 2) at {z: 20}\n}\nassembly {\n  lid hinge -x at {y: 15, z: 22} range [0, 90]\n}\ncheck top(lid, pose: \"lid=90\") >= 51\ncheck top(lid, pose: \"lid=min\") == 22\ncheck depth(lid, pose: \"lid=max\") <= 2.1\n";
    let m = evaluate(src);
    for c in &m.checks {
        assert_eq!(c.pass, Some(true), "{}: {}", c.text, c.detail);
    }
    assert!((num_after(&m.checks[0].detail, "top is ") - 52.0).abs() < 0.01, "{}", m.checks[0].detail);
}

// ------------------------------------------------------------------ (f) endless references

fn rod_and(clip: &str, endless: bool) -> String {
    format!(
        "part rod reference{} {{\n  r = cylinder(d: 6, h: 60) at {{x: 0, y: -30, z: 10}} along +y\n}}\npart clip material PLA {{\n  {clip}\n}}\ncheck assembles(clip, rod)\n",
        if endless { " endless: y" } else { "" }
    )
}
const RING: &str = "c = cylinder(d: 14, h: 6) at {x: 0, y: -3, z: 10} along +y\n  hole = cut cylinder(d: 6.6, h: 8) at {x: 0, y: -4, z: 10} along +y";
const OPEN_CLIP: &str = "c = cylinder(d: 14, h: 6) at {x: 0, y: -3, z: 10} along +y\n  hole = cut cylinder(d: 6.6, h: 8) at {x: 0, y: -4, z: 10} along +y\n  mouth = cut box(x: 6.6, y: 8, z: 10) at {x: 0, y: 0, z: 10}";

#[test]
fn assembles_says_when_it_slides_off_the_end_of_a_long_reference() {
    let m = evaluate(&rod_and(RING, false));
    let c = check(&m, "assembles(clip, rod)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("going past the end of `rod` (60 mm along y)") && c.detail.contains("`part rod reference endless: y`"), "{}", c.detail);
    // Marked endless: a closed ring cannot go on.
    let m = evaluate(&rod_and(RING, true));
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    let c = check(&m, "assembles(clip, rod)");
    assert_ne!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("(endless along y)"), "{}", c.detail);
    // An open clip goes on from the side.
    let m = evaluate(&rod_and(OPEN_CLIP, true));
    let c = check(&m, "assembles(clip, rod)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(!c.detail.contains("past the end"), "{}", c.detail);
}

#[test]
fn an_endless_reference_lets_the_part_slide_along_it_to_get_past_something_else() {
    // An open clip on an endless pole, down in a short sleeve: it slides up the pole out of
    // the sleeve, then off the pole sideways through its mouth. The sleeve is not the pole:
    // the clip sits inside it, so going past its end is not a hint to mark it endless.
    let src = "part pole reference endless: z {\n  r = cylinder(d: 6, h: 80) at {x: 0, y: 0, z: -40}\n}\npart sleeve fixed {\n  s = cylinder(d: 26, h: 20) at {x: 0, y: 0, z: -10}\n  bore = cut cylinder(d: 17, h: 22) at {x: 0, y: 0, z: -11}\n}\npart clip material PLA {\n  c = cylinder(d: 14, h: 6) at {x: 0, y: 0, z: 0}\n  hole = cut cylinder(d: 6.6, h: 8) at {x: 0, y: 0, z: -1}\n  mouth = cut box(x: 8, y: 6.2, z: 10) at {x: 5, y: 0, z: -2}\n}\ncheck assembles(clip)\n";
    let m = evaluate(src);
    let c = check(&m, "assembles(clip)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("toward -z") && c.detail.contains("in from -x"), "{}", c.detail);
    assert!(!c.detail.contains("past the end"), "{}", c.detail);
    // It still never comes off the pole's end: with the mouth closed it cannot go on.
    let m = evaluate(&src.replace("  mouth = cut box(x: 8, y: 6.2, z: 10) at {x: 5, y: 0, z: -2}\n", ""));
    let c = check(&m, "assembles(clip)");
    assert_ne!(c.pass, Some(true), "{}", c.detail);
}

#[test]
fn endless_takes_an_axis_and_is_for_reference_parts() {
    let m = verified(&rod_and(RING, false).replace("reference {", "reference endless {"));
    assert!(diag(&m, "E0584").fix.clone().unwrap().contains("endless: y"), "{:#?}", msgs(&m));
    let m = verified(&rod_and(RING, false).replace("part clip material PLA {", "part clip material PLA endless: z {"));
    let fix = diag(&m, "E0585").fix.clone().unwrap();
    assert!(fix.starts_with("`part clip reference endless: z {`"), "{fix}");
}

// ------------------------------------------------------------------ (g) where a hook catches

const SNAP: &str = "param w = 40\nparam d = 30\nparam h = 20\nparam wall = 2\nparam c = 0.3\nlet hook = snap_hook(w: 8, overlap: 0.8, l: 14, release: 50)\npart box material PETG {\n  body   = box(w, d, h)\n  cavity = cut pocket(inset: wall, depth: h - wall) on body.top\n  window = cut box(9, wall + 2, h: 3) at {x: 0, y: d / 2 - wall / 2, z: WZ} mirror y\n}\npart lid material PETG {\n  plate = box(w, d, h: 2) at {x: 0, y: 0, z: h}\n  hooks = add hook on plate.bottom at {x: 0, y: d / 2 - wall - c} toward +y mirror y\n}\ncheck latched(lid.hooks, box)\n";

#[test]
fn a_hook_that_does_not_catch_says_where_the_window_goes_and_that_window_latches() {
    // Too high: sunk in the wall; and none at all: in the air.
    for src in [SNAP.replace("WZ", "7"), SNAP.replace("WZ", "4").replace("  window = cut box(9, wall + 2, h: 3) at {x: 0, y: d / 2 - wall / 2, z: 4} mirror y\n", "")] {
        let m = evaluate(&src);
        let c = &m.checks[0];
        assert_eq!(c.pass, Some(false), "{}", c.detail);
        assert!(c.detail.contains("Where it catches copy [1]: material of `box` right behind the holding face at"), "{}", c.detail);
        // Each copy's opening as a cut line in `box`: with them the hooks latch.
        let cuts: Vec<String> = c.detail.split('`').filter(|t| t.starts_with("window_") && t.contains("= cut box(")).map(String::from).collect();
        assert_eq!(cuts.len(), 2, "{}", c.detail);
        let fixed = src.replace("  window = cut box(9, wall + 2, h: 3) at {x: 0, y: d / 2 - wall / 2, z: 7} mirror y\n", "").replace("on body.top\n", &format!("on body.top\n  {}\n", cuts.join("\n  ")));
        let m = evaluate(&fixed);
        assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
        assert_eq!(m.checks[0].pass, Some(true), "{fixed}\n{}", m.checks[0].detail);
    }
}

#[test]
fn a_single_hooks_window_line_does_not_reuse_a_name_the_part_has() {
    // One hook, and the other part already has a `window` (in the wrong place): the printed
    // line can be added as it is, next to the old one.
    let src = SNAP.replace("WZ", "7").replace(" mirror y\n}\npart lid", "\n}\npart lid").replace("toward +y mirror y", "toward +y");
    let m = evaluate(&src);
    let c = &m.checks[0];
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    let cut = c.detail.split('`').find(|t| t.contains("= cut box(")).unwrap_or_else(|| panic!("{}", c.detail)).to_string();
    assert!(cut.starts_with("window2 = "), "{cut}");
    let fixed = src.replace("on body.top\n", &format!("on body.top\n  {cut}\n"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
}

// ------------------------------------------------------------------ (h) contacts by feature

#[test]
fn a_contact_is_named_by_the_features_there_in_each_part() {
    // The bar's top is one plane with the spine's (one merged face); the other part has the
    // same feature names.
    let src = |b0: &str, b1: &str| {
        format!("part a material PETG {{\n  spine = box(x: 10, y: 6, z: 20) at {{x: 25, y: 0, z: 0}}\n  bar   = add box(x: 40, y: 6, z: 4) at {{x: 0, y: 0, z: 16}}\n}}\npart b material PETG {{\n  {b0} = box(x: 60, y: 6, z: 4) at {{x: -40, y: 0, z: 20.1}}\n  {b1} = add box(x: 2, y: 6, z: 0.8) at {{x: -11, y: 0, z: 19.4}}\n}}\nassembly {{\n  a slide -x range [0, 20]\n}}\n")
    };
    let m = evaluate(&src("base", "bump"));
    let w = diag(&m, "W0570");
    assert!(w.message.contains("`a.bar` against `b.bump` within"), "{}", w.message);
    let m = evaluate(&src("spine", "bar"));
    let w = diag(&m, "W0570");
    assert!(w.message.contains("`a.bar` against `b.bar` within"), "{}", w.message);
}
