//! What rounds 27 and 28 of the agent tests found.

use ploceus_eval::{Model, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:#?}", m.diags);
    m
}
fn check<'a>(m: &'a Model, of: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(of)).unwrap_or_else(|| panic!("no `{of}` in {:#?}", m.checks))
}
fn warned<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}
fn said(src: &str, code: &str) -> String {
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code}: {:#?}", m.diags));
    format!("{}; {}", d.message, d.fix.clone().unwrap_or_default())
}

/// A bought thing's weight may be worked out.
#[test]
fn weighs_takes_a_sum() {
    let m = built("param cells = 12 in 4..20\nparam m = 540 g\npart a reference weighs (cells * 45) g { b = box(60, 40, h: 20) }\npart b reference weighs m { b = box(60, 40, h: 20) at {x: 90} }\npart c reference weighs m * 2 { b = box(60, 40, h: 20) at {x: 180} }\ncheck mass(a) == 540 g\ncheck mass(b) == 540 g\ncheck mass(c) == 1080 g\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
    assert!(said("param m = 20\npart a reference weighs m { b = box(10, 10, h: 10) }\n", "E0108").contains("takes a weight"));
}

/// `mirror x mirror y` is both, as `mirror [x, y]` is: four of them.
#[test]
fn a_second_mirror_adds_to_the_first() {
    let of = |how: &str| built(&format!("part p material PLA {{\n  base = box(60, 40, 6)\n  a = add cylinder(d: 6, h: 10) on base.top at {{x: 20, y: 12}} {how}\n}}\ncheck volume(p) >= 14400 + 4 * 280\n")).checks[0].pass;
    assert_eq!((of("mirror x mirror y"), of("mirror [x, y]"), of("mirror x")), (Some(true), Some(true), Some(false)));
}

/// A rib swept up a helix stays pointing away from the axis, as an auger's flight does.
#[test]
fn an_outline_on_a_helix_does_not_roll_over() {
    let m = built("part a material PETG {\n  s = sweep(polygon([-6, -1], [6, -1], [6, 1], [-6, 1]), along: helix(d: 40, pitch: 30, turns: 4))\n}\ncheck width(a) >= 51.9\ncheck width(a) <= 52.1\ncheck height(a) <= 122.1\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
}

/// A name that is also a clause's word stands after `at`.
#[test]
fn a_list_called_joint_is_a_place() {
    built("let joint = [{x: 20, y: 0}, {x: -20, y: 0}]\npart a material PETG {\n  b = box(60, 60, h: 10)\n  h = cut hole(d: 5) on b.top at joint through\n}\n");
}

/// Joints written on one line of a loop, parted by `;`, stay apart in every copy.
#[test]
fn joints_on_one_line_of_a_loop() {
    let m = built("part base material PETG { b = box(200, 40, h: 10) }\nfor i in 1..2 { part arm[i] material PETG { q = box(5, 5, h: 5) at {x: i * 50 - 75, y: 0, z: 10} } }\nfor i in 1..2 { part lid[i] material PETG { q = box(5, 5, h: 5) at {x: i * 50 - 75, y: 0, z: 30} } }\nassembly {\n  for i in 1..2 { arm[i] slide +z range [0, 5]; lid[i] slide +z range [0, 10] }\n}\n");
    assert_eq!(m.parts.len(), 5);
}

/// The blank of a bar that stands askew in the model is no larger for it.
#[test]
fn a_flat_pattern_is_measured_as_it_would_be_cut() {
    for turn in [0, 35] {
        let m = built(&format!("part bar material dx51d made: sheet {{\n  p = box(100, 20, h: 2) spin {turn} deg\n}}\ncheck makeable(bar)\n"));
        assert!(check(&m, "makeable").detail.contains("100 × 20 mm flat"), "{}", check(&m, "makeable").detail);
    }
}

/// With several load cases, `keeps_shape` answers for the hottest.
#[test]
fn keeps_shape_takes_the_hottest_case() {
    let src = "part a material PLA {\n  b = box(40, 40, h: 6)\n}\nambient 25\nloadcase idle {\n  heat 0.1 W on a.b.top\n}\nloadcase busy {\n  heat 6 W on a.b.top\n}\ncheck keeps_shape(a)\n";
    let m = built(src);
    let c = check(&m, "keeps_shape");
    assert!(c.pass == Some(false) && c.detail.contains("`busy`"), "{}", c.detail);
}

/// A screw thread and the tapped hole it goes into share the ring between their diameters.
#[test]
fn a_drawn_thread_in_its_own_tapped_hole_does_not_collide() {
    let of = |hole: &str| {
        let m = built(&format!("part nut material steel_s235 {{\n  b = box(40, 40, h: 20)\n  t = cut thread({hole}, depth: 20) on b.top\n}}\npart rod material steel_s235 {{\n  r = thread(d: 16, pitch: 1.5, l: 40) at {{x: 0, y: 0, z: 0}}\n}}\n"));
        // (Nor are they locked together: it unscrews.)
        warned(&m, "W0520").len() + warned(&m, "W0577").len()
    };
    assert_eq!(of("d: 16, pitch: 1.5"), 0);
    assert_eq!(of("d: 12, pitch: 1.5"), 1);
}

/// A hole meant for one leg that runs on into another says what it cut there.
#[test]
fn a_hole_that_notches_the_part_further_along_says_so() {
    let m = built("part adapter material PETG {\n  plate = box(70, 70, h: 12)\n  neck = add cylinder(d: 40, h: 40) on plate.top\n  flange = add cylinder(d: 115, h: 14) on neck.top\n  m12 = cut hole(d: 14) on flange.top at circle(4, d: 85, start: 45) through\n}\n");
    assert!(warned(&m, "W0537").iter().any(|w| w.contains("m12") && w.contains("notch")), "{:#?}", m.diags);
}

/// What has no such face names the ones it has.
#[test]
fn a_face_that_is_not_there_names_the_others() {
    let s = said("part l material al5052 made: sheet {\n  body = stroke([0, 0], [0, 40], [60, 40], w: 3, h: 30)\n  a = cut hole(M4 clearance) on body.side(+x) through wall\n}\n", "E0514");
    assert!(s.contains("body.side(1)") && s.contains("body.side(end)"), "{s}");
    let s = said("part g material PETG {\n  b = box(60, 40, h: 20)\n  u = cut box(10, 60, h: 6)\n}\nfixed g.b.side(+x)\nload 10 N on g.u.top toward -z\n", "E0641");
    assert!(s.contains("closed end"), "{s}");
}

/// Plain numbers of a range are in the value's own unit, which is said where it matters.
#[test]
fn a_range_in_the_wrong_unit_says_which() {
    assert!(said("param w = 7 inch in 150..260\npart a material PETG { b = box(w, 10, h: 5) }\n", "E0401").contains("150 mm..260 mm"));
}

/// Twisted, a round bar is the same bar: what is cut from it or put on it comes out the same. Its
/// seam winds round with the twist, over more than a turn, and the far part of the side was taken
/// for outside.
#[test]
fn a_twisted_bar_can_be_cut() {
    let of = |turn: f64, then: &str| {
        let m = built(&format!("part a material PETG {{\n  core = cylinder(r: 8, h: 60)\n  flare = add cone(16, 37, h: 10) at {{x: 0, y: 0, z: 50}}\n  wind = twist({turn}, along: +z, from: 0, to: 60)\n  last = {then}\n}}\n"));
        m.parts[0].mass_props().unwrap().volume
    };
    for then in ["cut cylinder(d: 4, h: 5) at {x: 1, y: 0, z: 0}", "cut cylinder(d: 4, h: 40) at {x: -20, y: 0, z: 25} along +x", "cut box(10, 40, h: 12) at {x: 9, y: 0, z: 20}", "add box(30, 4, h: 5) at {x: 0, y: 0, z: 20}"] {
        let still = of(0.001, then);
        for turn in [180.0, 360.0, 361.0, 1300.0] {
            let v = of(turn, then);
            assert!((v - still).abs() < 1e-4 * still, "{then} at {turn}: {v} for {still}");
        }
    }
}
