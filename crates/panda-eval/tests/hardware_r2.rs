//! Round-2 eval fixes for bolts, nuts and measures (u24 lamp arm): every part a measure is
//! given is measured; a bolt through a plain hole is checked against the stack it passes; a
//! nut trap on a bolt's axis is its nut without `nut:`; every collision of a joint is said; a
//! later cut into the wall of a hole a bolt or hinge goes through is warned about.

use panda_eval::evaluate;

fn msgs(m: &panda_eval::Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {} | {}", d.code, d.message, d.fix.clone().unwrap_or_default())).collect()
}
fn check<'a>(m: &'a panda_eval::Model, text: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.contains(text)).unwrap_or_else(|| panic!("no check {text}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}
fn has(m: &panda_eval::Model, code: &str) -> bool {
    m.diags.iter().any(|d| d.code == code)
}
fn note<'a>(m: &'a panda_eval::Model, start: &str) -> &'a str {
    m.notes.iter().find(|n| n.starts_with(start)).map(|n| n.as_str()).unwrap_or_else(|| panic!("no note {start}: {:?}", m.notes))
}

/// An 8 mm arm with a groove under it (1.8 mm walls) and a thick disc.
const WALLS: &str = "part arm material PETG {\n  bar    = box(x: 150, y: 8, z: 18) at {x: 75, y: 0, z: 0}\n  groove = cut box(x: 170, y: 4.4, z: 5.6) at {x: 75, y: 0, z: -1}\n}\npart big material PETG {\n  disc = cylinder(d: 150, h: 22) at {x: 0, y: 200, z: 0}\n}\n";

#[test]
fn min_wall_measures_every_part_it_is_given() {
    let m = evaluate(&format!("{WALLS}check min_wall(big, arm) >= 2.5\ncheck min_wall(arm, big) >= 2.5\n"));
    for t in ["min_wall(big, arm)", "min_wall(arm, big)"] {
        let c = check(&m, t);
        assert_eq!(c.pass, Some(false), "{t}: {}", c.detail);
        assert!(c.detail.contains("1.8 mm in `arm`") && c.detail.contains("`big` 22 mm"), "{t}: {}", c.detail);
    }
    // One part: as before, no part named.
    let m = evaluate(&format!("{WALLS}check min_wall(arm) >= 1.6\n"));
    let c = check(&m, "min_wall(arm)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(!c.detail.contains("thinnest of"), "{}", c.detail);
}

#[test]
fn a_measure_of_one_part_refuses_more_parts_than_it_reads() {
    let m = evaluate(&format!("{WALLS}check volume(arm, big) >= 1 ml\ncheck height(arm, big) <= 30\ncheck tip_angle(big, arm) >= 5 deg\ncheck gap(arm, big, arm) >= 1\ncheck single_solid(arm, bigg)\n"));
    for (t, want) in [("volume(arm, big)", "write one check per part"), ("height(arm, big)", "write one check per part"), ("tip_angle(big, arm)", "with: [arm, head]"), ("gap(arm, big, arm)", "one check per pair"), ("single_solid(arm, bigg)", "did you mean `big`")] {
        let c = check(&m, t);
        assert_eq!(c.pass, None, "{t}: {}", c.detail);
        assert!(c.detail.contains(want), "{t}: {}", c.detail);
    }
}

/// A 20.6 mm fork (two 6 mm cheeks across an 8.6 mm slot), an M4 bolt through a plain hole.
const FORK: &str = "part fork material PETG {\n  bar  = box(x: 30, y: 20.6, z: 18) at {x: 0, y: 0, z: 0}\n  slot = cut box(x: 20, y: 8.6, z: 30) at {x: 8, y: 0, z: -5}\n  pin  = cut hole(d: 4.4) on bar.side(+y) at {x: 0, z: 9} through\nNUT}\nhardware M4x12 socket x1 at fork.pin\n";
const TRAP: &str = "  nut  = cut hex(M4 nut) on bar.side(-y) at {x: 0, z: 9}\n";

#[test]
fn a_bolt_through_a_plain_hole_is_checked_against_its_stack() {
    let src = FORK.replace("NUT", "");
    let m = evaluate(&src);
    let n = note(&m, "hardware: 1x M4x12 socket at `fork.pin`");
    assert!(n.contains("ends 8.6 mm inside the 20.6 mm stack"), "{n}");
    let w = m.diags.iter().find(|d| d.code == "W0730").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(w.fix.as_deref().unwrap_or("").contains("M4x25"), "{:?}", w.fix);
    // Long enough to come out: no warning, and the note says by how much.
    let m = evaluate(&src.replace("M4x12", "M4x30"));
    assert!(!has(&m, "W0730"), "{:#?}", msgs(&m));
    assert!(note(&m, "hardware: 1x M4x30").contains("9.4 mm out past the far side of the 20.6 mm stack"), "{:?}", m.notes);
    // A hole the screw does not fit through: said to be unchecked, not left silent.
    let m = evaluate(&src.replace("d: 4.4", "d: 3.2"));
    assert!(note(&m, "hardware: 1x M4x12").contains("length not checked (`fork.pin` is a plain d3.2 hole, narrower than an M4"), "{:?}", m.notes);
}

#[test]
fn a_nut_trap_on_the_bolt_axis_is_its_nut_without_nut_clause() {
    let src = FORK.replace("NUT", TRAP);
    let mut m = evaluate(&src);
    panda_eval::fixes::verify(&mut m, &src, None, std::time::Duration::from_secs(120));
    let w = m.diags.iter().find(|d| d.code == "W0685").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    let fix = w.fix.clone().unwrap_or_default();
    assert!(fix.contains("`hardware M4x25 socket x1 at fork.pin nut: fork.nut`") && fix.contains("(tried: it builds)"), "{fix}");
    assert!(note(&m, "hardware: 1x M4x12").contains("too short to pass through the captive nuts in `fork.nut`"), "{:?}", m.notes);
    assert!(note(&m, "hardware: M4x12 socket screws into captive nuts").contains("ends 5.4 mm before it reaches the nut"), "{:?}", m.notes);
    // Long enough: no warning; the nut is bought.
    let m = evaluate(&src.replace("M4x12", "M4x25"));
    assert!(!has(&m, "W0685") && !has(&m, "W0730"), "{:#?}", msgs(&m));
    assert!(note(&m, "bill of materials").contains("M4 nut (captive in `fork.nut`)"), "{:?}", m.notes);
    // A nut line of its own buys it once.
    let m = evaluate(&format!("{}hardware M4 hex_nut x1 at fork.nut\n", src.replace("M4x12", "M4x25")));
    let bom = note(&m, "bill of materials");
    assert!(bom.contains("M4 hex_nut") && !bom.contains("M4 nut (captive"), "{bom}");
}

#[test]
fn every_collision_of_a_joint_is_reported() {
    let src = "part post fixed material PETG {\n  a = box(x: 4, y: 10, z: 40) at {x: 30, y: 0, z: 0}\n  b = add box(x: 4, y: 10, z: 40) at {x: -30, y: 0, z: 0}\n}\npart arm material PETG {\n  bar = box(x: 50, y: 6, z: 4) at {x: 25, y: 0, z: 20}\n}\nassembly {\n  arm hinge +z at {x: 0, y: 0, z: 0} range [-10, 190]\n}\n";
    let m = evaluate(src);
    let ws: Vec<_> = m.diags.iter().filter(|d| d.code == "W0570").collect();
    assert_eq!(ws.len(), 1, "{:#?}", msgs(&m));
    let t = &ws[0].message;
    assert!(t.contains("`post.a`") && t.contains("also runs into `post` from 163.9") && t.contains("`post.b`") && t.contains("2 collisions"), "{t}");
}

/// A tongue turning on a pin through `pivot`, with a groove cut after it.
const TONGUE: &str = "part arm material PETG {\n  bar    = box(x: 60, y: 8, z: 18) at {x: 0, y: 0, z: 0}\n  pivot  = cut hole(d: 4.4) on bar.side(+y) at {x: 20, z: 9} through\n  CUT\n}\nassembly {\n  arm hinge -y at {x: 20, z: 9} range [-30, 30]\n}\n";

#[test]
fn a_later_cut_into_the_wall_of_a_pivot_hole_is_warned() {
    // Into the bore (z -1..9 against the bore's 6.8..11.2).
    let m = evaluate(&TONGUE.replace("CUT", "groove = cut box(x: 30, y: 4.4, z: 10) at {x: 20, y: 0, z: -1}"));
    let w = m.diags.iter().find(|d| d.code == "W0731").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(w.message.contains("`groove` breaks into the wall of `pivot`") && w.message.contains("`arm` hinge"), "{}", w.message);
    assert!(w.fix.as_deref().unwrap_or("").contains("its z top from 9 to 5.8 or less"), "{:?}", w.fix);
    // Half a millimetre of wall left.
    let m = evaluate(&TONGUE.replace("CUT", "groove = cut box(x: 30, y: 4.4, z: 7.3) at {x: 20, y: 0, z: -1}"));
    let w = m.diags.iter().find(|d| d.code == "W0731").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(w.message.contains("leaves only 0.5 mm of wall around `pivot`"), "{}", w.message);
    // Clear of it, a slit right across it, a nut trap on its axis: meant to be there.
    for cut in [
        "groove = cut box(x: 30, y: 4.4, z: 6) at {x: 20, y: 0, z: -1}",
        "slit = cut box(x: 30, y: 2, z: 30) at {x: 20, y: 0, z: -5}",
        "nut = cut hex(M4 nut) on bar.side(-y) at {x: 20, z: 9}",
    ] {
        let m = evaluate(&TONGUE.replace("CUT", cut));
        assert!(!has(&m, "W0731"), "{cut}: {:#?}", msgs(&m));
    }
}
