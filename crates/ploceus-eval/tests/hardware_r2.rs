//! Round-2 eval fixes for bolts, nuts and measures (u24 lamp arm): every part a measure is
//! given is measured; a bolt through a plain hole is checked against the stack it passes; a
//! nut trap on a bolt's axis is its nut without `nut:`; every collision of a joint is said; a
//! later cut into the wall of a hole a bolt or hinge goes through is warned about.

use ploceus_eval::evaluate;

fn msgs(m: &ploceus_eval::Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {} | {}", d.code, d.message, d.fix.clone().unwrap_or_default())).collect()
}
fn check<'a>(m: &'a ploceus_eval::Model, text: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.contains(text)).unwrap_or_else(|| panic!("no check {text}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}
fn has(m: &ploceus_eval::Model, code: &str) -> bool {
    m.diags.iter().any(|d| d.code == code)
}
fn note<'a>(m: &'a ploceus_eval::Model, start: &str) -> &'a str {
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
    assert!(note(&m, "hardware: 1x M4x12").contains("length not checked (`fork.pin` is a plain d3.2 hole, narrower than an M4; cut it `hole(M4 tap)` if the screw threads into it"), "{:?}", m.notes);
}

#[test]
fn a_nut_trap_on_the_bolt_axis_is_its_nut_without_nut_clause() {
    let src = FORK.replace("NUT", TRAP);
    let mut m = evaluate(&src);
    ploceus_eval::fixes::verify(&mut m, &src, None, std::time::Duration::from_secs(120));
    let w = m.diags.iter().find(|d| d.code == "W0685").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    let fix = w.fix.clone().unwrap_or_default();
    assert!(fix.contains("`hardware M4x25 socket x1 at fork.pin nut: fork.nut`") && fix.contains("(tried: it builds)"), "{fix}");
    assert!(note(&m, "hardware: 1x M4x12").contains("too short to pass through the captive nuts in `fork.nut`"), "{:?}", m.notes);
    assert!(note(&m, "hardware: M4x12 socket screws into captive nuts").contains("ends 5.2 mm before it reaches the nut"), "{:?}", m.notes);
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

/// A bore much wider than the screw that passes down it is room for it: a relief hole into that
/// is no matter; into the hole the screw does fit, it is.
#[test]
fn a_wide_bore_round_a_screw_is_not_its_hole() {
    let with = |d: f64| evaluate(&format!("part body material steel {{\n  b = cylinder(d: 30, h: 40)\n  bore = cut cylinder(d: {d}, h: 41) at {{x: 0, y: 0, z: 0}}\n  relief = cut box(20, 4, 4) at {{x: 10, y: 1, z: 20}}\n}}\nhardware M8x50 socket head screw x1 at body.bore\n"));
    assert!(!has(&with(14.5), "W0731"), "{:#?}", msgs(&with(14.5)));
    assert!(has(&with(8.4), "W0731"), "{:#?}", msgs(&with(8.4)));
}

// Verifier's cases: the same problems in other shapes an agent writes.

#[test]
fn min_wall_takes_a_list_of_parts_too() {
    let m = evaluate(&format!("{WALLS}check min_wall([big, arm]) >= 2.5\n"));
    let c = check(&m, "min_wall(");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("1.8 mm in `arm`") && c.detail.contains("`big` 22 mm"), "{}", c.detail);
}

#[test]
fn a_nut_trap_the_screw_cannot_reach_is_not_its_nut() {
    // The screw threads into a blind tap hole; a trap in another part far down the same line
    // is not its nut (nor is one past a wide gap of air).
    let src = "part base material PETG {\n  block = box(x: 40, y: 40, z: 10) at {x: 0, y: 0, z: 0}\n  tap   = cut hole(M3 tap, depth: 8) on block.top at {x: 0, y: 0}\n}\npart plate material PETG {\n  p     = box(x: 40, y: 40, z: 4) at {x: 0, y: 0, z: 10}\n  hole1 = cut hole(M3 clearance) on p.top at {x: 0, y: 0} through\n}\npart cap material PETG {\n  c     = box(x: 30, y: 30, z: 8) at {x: 0, y: 0, z: -80}\n  trap  = cut hex(M3 nut) on c.bottom at {x: 0, y: 0}\n}\nhardware M3x10 socket x1 at plate.hole1\n";
    let m = evaluate(src);
    assert!(!has(&m, "W0685"), "{:#?}", msgs(&m));
    assert!(note(&m, "hardware: 1x M3x10").contains("thread 6 mm into `base`"), "{:?}", m.notes);
    let m = evaluate(&src.replace("M3 tap, depth: 8", "M3 clearance").replace("on block.top at {x: 0, y: 0}\n", "on block.top at {x: 0, y: 0} through\n"));
    assert!(!has(&m, "W0685"), "{:#?}", msgs(&m));
}

#[test]
fn a_bolt_through_plain_cylinder_bores_is_checked_from_where_it_goes_in() {
    // Two plates, each bored by a cylinder placed from below: the bolt goes in at the upper
    // plate's top and passes both.
    let src = "part lower material PETG {\n  p = box(x: 40, y: 40, z: 6) at {x: 0, y: 0, z: 0}\n  h = cut cylinder(d: 4.4, h: 20) at {x: 0, y: 0, z: -5}\n}\npart upper material PETG {\n  p = box(x: 40, y: 40, z: 6) at {x: 0, y: 0, z: 6}\n  h = cut cylinder(d: 4.4, h: 20) at {x: 0, y: 0, z: -5}\n}\nhardware M4x8 socket x1 at upper.h\n";
    let mut m = evaluate(src);
    ploceus_eval::fixes::verify(&mut m, src, None, std::time::Duration::from_secs(120));
    let w = m.diags.iter().find(|d| d.code == "W0730").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(w.message.contains("ends 4 mm inside the 12 mm of `upper`, `lower`"), "{}", w.message);
    let fix = w.fix.clone().unwrap_or_default();
    assert!(fix.contains("`hardware M4x18 socket x1 at upper.h nut: lock` (tried: it builds)"), "{fix}");
    // A cross bore placed from beyond the part: its stack is the part, not the air before it.
    let m = evaluate("part clevis material PETG {\n  body = box(x: 12, y: 30, z: 20) at {x: 0, y: 0, z: 0}\n  pin  = cut cylinder(d: 4.4, h: 40) along +x at {x: -20, y: 0, z: 10}\n}\nhardware M4x16 socket x1 at clevis.pin\n");
    assert!(!has(&m, "W0730"), "{:#?}", msgs(&m));
    assert!(note(&m, "hardware: 1x M4x16").contains("its tip 4 mm out past the far side of the 12 mm stack"), "{:?}", m.notes);
}

#[test]
fn a_cut_into_a_pivot_wall_is_warned_whichever_comes_first_but_not_a_mouth_or_a_slot() {
    // The groove written before the hole splits its wall all the same.
    let m = evaluate("part arm material PETG {\n  bar    = box(x: 60, y: 8, z: 18) at {x: 0, y: 0, z: 0}\n  groove = cut box(x: 30, y: 4.4, z: 10) at {x: 20, y: 0, z: -1}\n  pivot  = cut hole(d: 4.4) on bar.side(+y) at {x: 20, z: 9} through\n}\nassembly {\n  arm hinge -y at {x: 20, z: 9} range [-30, 30]\n}\n");
    let w = m.diags.iter().find(|d| d.code == "W0731").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(w.message.contains("`groove` breaks into the wall of `pivot`"), "{}", w.message);
    // A snap-in cradle: a mouth narrower than the shaft, open along the bore's whole length.
    let cradle = "part stand material PETG {\n  post  = box(x: 6, y: 24, z: 40) at {x: 0, y: 0, z: 0}\n  bore  = cut cylinder(d: 10.5, h: 8) along +x at {x: -4, y: 0, z: 30}\n  mouth = cut box(x: 8, y: 8.4, z: 14) at {x: 0, y: 0, z: 30}\n}\npart reel material PETG {\n  axle = cylinder(d: 10, h: 20) along +x at {x: -10, y: 0, z: 30}\n}\nassembly {\n  reel hinge +x at {x: 0, y: 0, z: 30}\n}\n";
    let m = evaluate(cradle);
    assert!(!has(&m, "W0731"), "{:#?}", msgs(&m));
    // A fork's slot cut after the bolt hole, ending a fraction short of the bore's far side.
    let m = evaluate("part fork material PETG {\n  bar  = box(x: 30, y: 20.6, z: 18) at {x: 0, y: 0, z: 0}\n  pin  = cut hole(d: 4.4) on bar.side(+y) at {x: 0, z: 9} through\n  slot = cut box(x: 20, y: 8.6, z: 30) at {x: 8, y: 0, z: -5}\n}\nhardware M4x25 socket x1 at fork.pin\n");
    assert!(!has(&m, "W0731"), "{:#?}", msgs(&m));
}

/// A shock put together from three reference parts, bought as one.
const SHOCK: &str = "param eye = 8\npart mount material al6061 made: machined {\n  b = box(40, 30, h: 10)\n  h = cut hole(d: eye + 0.2) through on b.top\n}\npart shock_body reference material al6061 { body = cylinder(d: 40, h: 90) at {z: 10} }\npart shaft reference material steel { rod = cylinder(d: 10, h: 100) at {z: 60} }\npart spring reference material steel { coil = tube(od: 54, id: 44, h: 80) at {z: 15} }\nassembly { shaft slide +z range [0, 20] }\n";

#[test]
fn parts_drawn_can_be_one_thing_to_buy() {
    let m = evaluate(&format!("{SHOCK}hardware \"Air shock, 190x45 mm\" x1 as [shock_body, shaft, spring] @\"https://example.com/shock\" \"rear\"\n"));
    assert!(m.diags.is_empty(), "{:?}", msgs(&m));
    let l = &m.hardware[0];
    assert_eq!((l.drawn.join(" "), l.source.as_deref(), l.note.as_deref()), ("shock_body shaft spring".into(), Some("https://example.com/shock"), Some("rear")));
    let bom = note(&m, "bill of materials");
    assert!(bom.ends_with("; buy Air shock, 190x45 mm (rear)"), "{bom}");
    assert!(ploceus_eval::hardware::csv(&m).contains("buy,1,\"Air shock, 190x45 mm\",,https://example.com/shock,rear\n"));
    // Without the link they are three things of nobody's, and what each does by itself is told.
    let m = evaluate(SHOCK);
    assert!(note(&m, "bill of materials").ends_with("; not made here shock_body, shaft, spring"));
    assert!(has(&m, "W0570") && has(&m, "W0548"), "{:?}", msgs(&m));
}

#[test]
fn what_is_bought_is_not_made_here() {
    for (as_, got) in [("mount", "got `mount`, which is made here"), ("mount.b", "got feature `b`"), ("", "got nothing")] {
        let m = evaluate(&format!("{SHOCK}hardware \"Air shock\" x1 as {as_}\n"));
        assert!(m.diags.iter().any(|d| d.code == "E0586" && d.message.ends_with(got)), "{as_}: {:?}", msgs(&m));
    }
    // A thing of the catalogue drawn by hand is bought once, by its line.
    let m = evaluate(&format!("{SHOCK}part b reference {{ race = std.bearing(608) at {{x: 100}} }}\nhardware 608 bearing x2 as b\n"));
    assert_eq!(m.hardware.iter().map(|l| (l.count, l.drawn.len())).collect::<Vec<_>>(), [(2, 1)], "{:?}", msgs(&m));
}

#[test]
fn shapes_are_there_before_the_checks() {
    use std::{cell::RefCell, rc::Rc};
    let src = format!("{SHOCK}check height(mount) == 10\nhardware \"Air shock\" x1 as shaft\n");
    let early: Rc<RefCell<Option<ploceus_eval::Model>>> = Rc::default();
    let to = early.clone();
    let whole = ploceus_eval::progress::evaluate_showing(&src, None, move |m| *to.borrow_mut() = Some(m));
    let early = early.take().expect("the shapes");
    assert_eq!((early.parts.len(), early.checks.len(), early.hardware.len()), (4, 0, 0));
    assert_eq!((whole.parts.len(), whole.checks.len(), whole.hardware.len()), (4, 1, 1));
    let shapes = ploceus_eval::progress::shapes(&src, None);
    assert!(shapes.checks.is_empty() && shapes.notes.iter().all(|n| !n.starts_with("motion")));
    for (a, b) in whole.parts.iter().zip(early.parts.iter().zip(&shapes.parts)) {
        let v = |p: &ploceus_eval::PartModel| p.mass_props().map(|m| m.volume.to_bits());
        assert!(v(a) == v(b.0) && v(a) == v(b.1), "{}", a.name);
    }
    // And they are not taken for the whole design by the next build of it.
    assert_eq!(evaluate(&src).checks.len(), 1);
}
