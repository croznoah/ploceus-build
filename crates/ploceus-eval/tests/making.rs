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

/// Shallow or deep, narrow or wide: a pocket open at the top has only its corners told.
#[test]
fn a_cutter_reaches_the_walls_of_every_open_pocket() {
    for (w, depth) in [(6, 2.0), (6, 3.0), (6, 3.5), (8, 2.0), (8, 5.0), (12, 1.0), (20, 9.0)] {
        let m = build(&format!("part b material al6061 made: machined {{\n  s = box(80, 50, h: 12)\n  p = cut box(10, {w}, depth: {depth}) on s.top at {{x: 28, y: 0}}\n}}\n"));
        assert_eq!(codes(&m), ["W0760"], "{w} wide, {depth} deep: {:?}", only(&m).found);
    }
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
    assert_eq!(only(&m).takes, "2 mm sheet, 1 bend, 79.7 × 20 mm flat");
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
    let holes = |of: &str| build(&format!("part p material {of} made: cut {{\n  s = box(80, 60, h: 6)\n  h = cut hole(d: 10, depth: 3) on s.top\n  k = cut hole(d: 2) on s.top at {{x: 20, y: 0}} through\n}}\n"));
    assert_eq!(codes(&holes("steel")), ["W0768", "W0769"]);
    // In wood they are the drill's work, and the note says which.
    let m = holes("plywood");
    assert_eq!(codes(&m), [""; 0], "{:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.text.contains("then drilled: `h`")), "{:?}", m.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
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

mod flat {
    use super::*;
    use ploceus_eval::making::pattern::{Cut, Flat};

    fn flat(src: &str) -> Result<Flat, String> {
        only(&build(src)).flat.clone().expect("out of sheet")
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-3, "{a} is not {b}");
    }

    /// Two legs and what goes into the bend: 90° of r + K·t, K as measured on aluminium in a shop, and
    /// by DIN 6935 in a wide bend.
    #[test]
    fn a_strap_unrolls_to_its_legs_and_its_bend() {
        let f = flat("part s material al5052 made: sheet {\n  b = box(80, 20, h: 2)\n  h = cut hole(d: 5) on b.top at {x: -20, y: 0} through\n  c = bend(90 deg, toward: +z, r: 3, at: 10)\n}\n").unwrap();
        let bend = std::f64::consts::FRAC_PI_2 * (3.0 + 2.0 * 0.42);
        // (The leg past the bend: 30 less the 2π of its middle layer.)
        near(f.size.x, 50.0 + bend + 30.0 - std::f64::consts::TAU);
        near(f.size.y, 20.0);
        assert_eq!((f.cuts.len(), f.folds.len()), (2, 1));
        assert!(matches!(f.cuts[1], Cut::Circle { r, .. } if (r - 2.5).abs() < 1e-9), "{:?}", f.cuts);
        let b = f.folds[0];
        assert!(b.up && (b.angle - 90.0).abs() < 1e-6 && (b.r - 3.0).abs() < 1e-6, "{b:?}");
        near(b.length, bend);
        near(b.from.distance(b.to), 20.0);
        let f = flat("part s material al5052 made: sheet {\n  b = box(80, 20, h: 2)\n  c = bend(90 deg, toward: +z, r: 8, at: 10)\n}\n").unwrap();
        near(f.folds[0].length, std::f64::consts::FRAC_PI_2 * (8.0 + (0.65 + 0.5 * 4f64.log10())));
        // A shop's own deduction, SendCutSend: 0.125 in mild steel, 0.119 thick, 0.063 inside: 0.1955 in.
        let m = ploceus_eval::material::lookup("steel").unwrap();
        let (r, t) = (0.063 * 25.4, 0.119 * 25.4);
        let less = 2.0 * (r + t) - std::f64::consts::FRAC_PI_2 * (r + t * ploceus_eval::making::pattern::neutral(m, r, t));
        assert!((less / 25.4 - 0.1955).abs() < 0.003, "{}", less / 25.4);
    }

    /// The material's own K-factor, where the shop has measured one.
    #[test]
    fn a_shop_can_give_its_own_k_factor() {
        let f = flat("material mine { from: al5052, k_factor: 0.5 }\npart s material mine made: sheet {\n  b = box(80, 20, h: 2)\n  c = bend(90 deg, toward: +z, r: 3, at: 10)\n}\ncheck flat_length(s) <= 80 mm\n").unwrap();
        near(f.size.x, 80.0);
    }

    #[test]
    fn a_tray_of_four_sides_and_a_zed() {
        let f = flat("part c material al5052 made: sheet {\n  b = box(100, 60, h: 1.5)\n  corner = cut box(24, 24, depth: 1.5) on b.top at {x: 50, y: 30}, {x: -50, y: 30}, {x: 50, y: -30}, {x: -50, y: -30} through\n  c = bend(90 deg, along: +x, toward: +z, r: 2.5, at: 39)\n  d = bend(90 deg, along: -x, toward: +z, r: 2.5, at: -39)\n  e = bend(90 deg, along: +y, toward: +z, r: 2.5, at: 19)\n  g = bend(90 deg, along: -y, toward: +z, r: 2.5, at: -19)\n}\n").unwrap();
        assert_eq!((f.cuts.len(), f.folds.len()), (1, 4));
        assert!(f.folds.iter().all(|b| b.up));
        assert!(matches!(&f.cuts[0], Cut::Path(p) if p.len() == 12), "{:?}", f.cuts);
        let f = flat("part zed material steel made: sheet {\n  b = box(120, 40, h: 2)\n  c = bend(90 deg, toward: +z, r: 3, at: 20)\n  d = bend(60 deg, along: -x, toward: -z, r: 4, at: -20)\n}\n").unwrap();
        assert_eq!(f.folds.iter().filter(|b| b.up).count(), 1);
    }

    /// A bend with a hole and a notch in it is one bend; what is not cut through is for later.
    #[test]
    fn what_is_cut_through_is_in_it_and_the_rest_is_said() {
        let f = flat("part s material al5052 made: sheet {\n  b = box(80, 40, h: 3)\n  n = cut hole(d: 12) on b.top at {x: 12, y: 0} through\n  m = cut hole(M4 countersunk) on b.top at {x: -20, y: 0} through\n  k = cut box(30, 10, depth: 3) on b.top at {x: 30, y: 18}\n  l = cut text(\"AB\", size: 6, depth: 0.3) on b.top at {x: -25, y: -12}\n  c = bend(90 deg, toward: +z, r: 5, at: 10)\n}\n").unwrap();
        assert_eq!((f.cuts.len(), f.folds.len()), (3, 1), "{f:?}");
        assert!(f.after.iter().any(|a| a.contains("countersink")) && f.after.iter().any(|a| a.contains("0.3 mm deep")), "{:?}", f.after);
        assert!(f.cuts.iter().any(|c| matches!(c, Cut::Circle { r, .. } if *r > 2.0 && *r < 2.6)), "{:?}", f.cuts);
        // A wide plain hole is only that.
        let f = flat("part s material al5052 made: sheet {\n  b = box(80, 40, h: 2)\n  n = cut hole(d: 22) on b.top at {x: 20, y: 0} through\n}\n").unwrap();
        assert!(f.after.is_empty() && f.cuts.len() == 2, "{f:?}");
        let f = flat("part p material plywood made: cut {\n  s = rounded_box(80, 60, r: 10, h: 6)\n  h = cut hole(d: 10) on s.top through\n  q = cut hole(d: 8, depth: 3) on s.top at {x: 20, y: 0}\n}\n").unwrap();
        assert_eq!((f.cuts.len(), f.after.len()), (2, 1));
        // Its corners are arcs, not many short lines.
        assert!(matches!(&f.cuts[0], Cut::Path(p) if p.len() == 8 && p.iter().filter(|x| x.1 != 0.0).count() == 4), "{:?}", f.cuts[0]);
    }

    /// A half pipe unrolls to half way round its middle layer.
    #[test]
    fn a_rolled_part_unrolls() {
        let f = flat("part s material steel made: sheet {\n  b = cylinder(d: 104, h: 60)\n  s = cut cylinder(d: 100, h: 60) at {x: 0, y: 0, z: 0}\n  k = cut box(60, 120, h: 60) at {x: -30, y: 0, z: 0}\n}\n").unwrap();
        // (K is a half for a bend this wide.)
        near(f.size.x.max(f.size.y), std::f64::consts::PI * 51.0);
        assert_eq!((f.folds.len(), f.cuts.len()), (1, 1));
        near(f.folds[0].angle, 180.0);
    }

    #[test]
    fn what_cannot_lie_flat_says_why() {
        let why = |body: &str| flat(&format!("part s material steel made: sheet {{\n{body}}}\n")).unwrap_err();
        assert!(why("  b = box(60, 40, h: 2)\n  w = add box(2, 40, h: 30) at {x: 29, y: 0, z: 0}\n").contains("is sharp"));
        assert!(why("  b = cylinder(d: 40, h: 60)\n  s = cut cylinder(d: 36, h: 60) at {x: 0, y: 0, z: 0}\n").contains("closes on itself"));
        assert!(why("  b = rounded_box(100, 60, r: 5, h: 20)\n  r = fillet b.bottom.edges 5\n  s = shell b.top 2\n").contains("curves two ways"));
        assert!(why("  b = rounded_box(100, 60, r: 8, h: 20)\n  s = cut rounded_box(96, 56, r: 6, h: 20) at {x: 0, y: 0, z: 0}\n").contains("closes on itself"));
        let m = build("part s material steel made: machined {\n  b = box(60, 40, h: 20)\n}\ncheck flat_length(s) <= 80 mm\n");
        assert!(m.checks[0].pass.is_none() && m.checks[0].detail.contains("made: sheet"), "{:?}", m.checks);
    }
}

/// The tray's size is what was asked for, it is one thickness all over, and it lies flat as the
/// four walls folded down: each adds its height less what the bend saves.
#[test]
fn a_folded_tray_is_one_bent_sheet_with_its_walls_named() {
    let m = build("part tray material ss304 made: sheet {\n  body = folded_tray(300, 200, h: 45, t: 1.5, r: 1.5)\n  out = cut hole(d: 10) on body.bottom at {x: 100, y: 50} through 3\n  hang = cut hole(d: 5) on body.back.side(+y) at {x: 0, z: 25} through 5\n  left = cut hole(d: 5) on body.left.side(-x) at {y: 0, z: 25} through 5\n}\ncheck makeable(tray)\ncheck width(tray) == 300\ncheck depth(tray) == 200\ncheck height(tray) == 45\ncheck single_solid(tray)\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    assert!(m.checks[0].detail.contains("4 bends"), "{}", m.checks[0].detail);
    let at = |f: &str| m.parts[0].features.iter().find(|x| x.name == f).unwrap().summary.clone();
    assert!(at("hang").contains("body.back.side(+y)"), "{}", at("hang"));
    // Sizes no sheet folds to are refused where the tray is, not inside the shape.
    let bad = ploceus_eval::evaluate("part tray material ss304 {\n  body = folded_tray(20, 10, h: 3)\n}\n");
    let d = bad.diags.iter().find(|d| d.code == "E0562").expect("refused");
    assert!(d.message.contains("`folded_tray` cannot be made with these sizes"), "{}", d.message);
    assert_eq!(bad.errors(), 1);
    // A wall that is not there says which are.
    let none = ploceus_eval::evaluate("part tray material ss304 {\n  body = folded_tray(100, 80, h: 30)\n  h = cut hole(d: 5) on body.back.side(nose) through 5\n}\n");
    let d = none.diags.iter().find(|d| d.code == "E0311").expect("refused");
    assert!(d.fix.as_deref().unwrap_or("").contains("`.side(+y)`"), "{:?}", d.fix);
}

/// A design's own component of the same name is the one used.
#[test]
fn a_component_of_the_design_goes_before_a_shape_of_that_name() {
    let m = build("component folded_tray(w) {\n  b = box(w, w, h: 2)\n}\npart p material PLA {\n  body = folded_tray(30)\n}\ncheck height(p) == 2\n");
    assert_eq!(m.checks[0].pass, Some(true));
}

/// What has square corners goes all the way into a routed opening, and the bit gets into every
/// corner of it: a plain box cannot be cut, this can.
#[test]
fn a_routed_opening_takes_a_square_tab() {
    let m = build("part panel material plywood made: cut {\n  body = box(200, 120, h: 18)\n  mouth = cut routed_box(80.2, 18.2, h: 20, bit: 6) at {x: 0, y: 0, z: -1}\n}\npart tab material plywood made: cut {\n  body = box(80, 18, h: 60) at {x: 0, y: 0, z: -20}\n}\ncheck gap(tab, panel) >= 0.09\ncheck makeable(panel)\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
}

/// Every point as far from its neighbours as asked, all of them inside, none missing.
#[test]
fn hexgrid_is_a_honeycomb() {
    let points = |of: &str| {
        let m = build(&format!("part p material PLA {{\n  body = box(200, 200, h: 4)\n  h = cut hole(d: 4) on body.top at {of} through\n}}\n"));
        let s = m.parts[0].features[1].summary.clone();
        s.rsplit_once(" x").map_or(1, |x| x.1.trim().parse::<usize>().unwrap())
    };
    // Six round one, then twelve round those.
    assert_eq!(points("hexgrid(10, d: 21)"), 7);
    assert_eq!(points("hexgrid(10, d: 41)"), 19);
    // Rows 8.66 apart: five of them in 40, of 5, 4, 5, 4, 5.
    assert_eq!(points("hexgrid(10, w: 41, h: 40)"), 23);
    let bad = ploceus_eval::evaluate("part p material PLA {\n  body = box(200, 200, h: 4)\n  h = cut hole(d: 4) on body.top at hexgrid(10) through\n}\n");
    assert!(bad.diags.iter().any(|d| d.code == "E0320" && d.message.contains("`d:` for a circle")), "{:?}", bad.diags);
}

/// Copies longer than they are far apart run into each other: said so, not "in the air".
#[test]
fn copies_that_run_into_each_other_are_not_in_the_air() {
    let m = ploceus_eval::evaluate("part p material PLA {\n  body = box(200, 60, h: 4)\n  v = cut slot(20, 3) on body.top at row(5, 15) through\n}\n");
    let d = m.diags.iter().find(|d| d.code == "W0514").expect("told");
    assert!(d.message.contains("run into each other"), "{}", d.message);
}

/// What is wrong with one part, each finding's code and words.
fn found(made: &str, material: &str, lines: &str, before: &str) -> Vec<(&'static str, String)> {
    let m = build(&format!("{before}part p material {material} made: {made} {{\n  {lines}\n}}\n"));
    only(&m).found.iter().map(|f| (f.code, f.says.clone())).collect()
}

const WAYS: [(&str, &str); 4] = [("machined", "al6061"), ("cut", "steel"), ("moulded", "abs"), ("cast", "zamak3")];

const GEARS: [&str; 9] = [
    "g = gear(teeth: 24, module: 1.5, h: 4)",
    "g = gear(teeth: 11, module: 2, h: 4)",
    "g = gear(teeth: 24, module: 1.5, h: 4, chamfer: 0.4)",
    "g = gear(teeth: 24, module: 1.5, h: 4)\n  r = chamfer g.top.edges 0.3 mm",
    "g = gear(teeth: 24, module: 1.5, h: 8, helix: 20 deg)",
    "g = bevel_gear(teeth: 20, module: 2, mate: 30, face: 8)",
    "g = rack(teeth: 12, module: 1.5, h: 4)",
    "g = worm(module: 1.5, d: 18, l: 30)",
    "g = ring_gear(teeth: 48, module: 1.5, h: 4)",
];

/// Teeth are what a gear is, not sharp corners, thin walls, lumps or walls with no draft: of any
/// kind of gear, made any way, on its own or inside a component.
#[test]
fn the_teeth_of_a_gear_are_no_fault() {
    let teeth = ["flank", "tip", "root"];
    let mut bad = Vec::new();
    for (made, material) in WAYS {
        for g in GEARS {
            let part = format!("component wheel() {{\n  {g}\n}}\n");
            for (lines, before) in [(g, ""), ("w = wheel()", part.as_str())] {
                for (code, says) in found(made, material, lines, before) {
                    // (Sheet is flat: what is slanted is not cut out of it.)
                    if code != "W0768" && (made == "machined" || teeth.iter().any(|t| says.contains(&format!(".{t}")))) {
                        bad.push(format!("{made} {lines} {before}: {code} {says}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // A plain gear in sheet or cast is as thick as its body, not as its teeth.
    assert_eq!(found("cut", "steel", GEARS[0], ""), []);
    assert!(found("cast", "zamak3", GEARS[0], "").iter().all(|f| f.0 != "W0771"));
}

/// A gear's own faults are still told.
#[test]
fn what_is_wrong_with_the_rest_of_a_gear_is_told() {
    let is = |made: &str, material: &str, lines: &str, code: &str, words: &str| {
        let f = found(made, material, lines, "");
        assert!(f.iter().any(|x| x.0 == code && x.1.contains(words)), "{lines}: {code} {words} not in {f:?}");
    };
    is("machined", "al6061", "g = gear(teeth: 40, module: 1.5, h: 10)\n  p = cut box(20, 14, depth: 6) on g.top", "W0760", "4 sharp inside corners");
    // The rim left between the roots and a wide bore.
    is("machined", "al6061", "g = gear(teeth: 24, module: 1.5, h: 8)\n  p = cut hole(d: 31.4) on g.top through", "W0764", "a wall 0.4");
    is("cast", "zamak3", "g = gear(teeth: 24, module: 1.5, h: 8)\n  p = cut hole(d: 8) on g.top through", "W0770", "`p.bore`");
    is("cut", "steel", "g = gear(teeth: 30, module: 1, h: 6)", "W0769", "teeth 1.7");
    is("cut", "steel", "g = gear(teeth: 24, module: 1.5, h: 8, helix: 20 deg)", "W0768", "not flat sheet");
    // Two gears on one shaft: straight teeth do not come out past each other sideways.
    is("cast", "zamak3", "a = gear(teeth: 24, module: 1.5, h: 4)\n  m = add cylinder(d: 14, h: 4) on a.top\n  b = add gear(teeth: 24, module: 1.5, h: 4) on m.top", "W0772", "flank");
}

/// Corners that a pointed cutter or a broach leaves as they are drawn need no round; those closed
/// at an end, or all the way round, do.
#[test]
fn a_vee_and_a_keyway_are_sharp_as_they_are() {
    let milled = |lines: &str| -> Vec<&'static str> { found("machined", "al6061", lines, "").into_iter().map(|f| f.0).collect() };
    // Teeth drawn by hand: a star's, and a ratchet's.
    let wheel = |tip: f64| {
        let at = |r: f64, turn: f64| format!("[{:.4}, {:.4}]", r * (turn.to_radians()).cos(), r * (turn.to_radians()).sin());
        let pts: Vec<String> = (0..24).flat_map(|i| [at(17.0, 15.0 * i as f64), at(21.0, 15.0 * (i as f64 + tip))]).collect();
        format!("s = polygon([{}], h: 8)", pts.join(", "))
    };
    assert_eq!(milled(&wheel(0.5)), [""; 0]);
    assert_eq!(milled(&wheel(0.0)), [""; 0]);
    let vee = |h: f64, z: f64| format!("s = box(40, 20, h: 12)\n  v = cut polygon([[-2, 12], [0, 4], [2, 12]], h: {h}) at {{x: 0, y: 0, z: {z}}}");
    assert_eq!(milled(&vee(80.0, -20.0)), [""; 0]);
    assert_ne!(milled(&vee(8.0, 2.0)), [""; 0], "closed at both ends");
    let key = |tall: f64, h: f64, z: f64| format!("c = cylinder(d: 30, h: {tall})\n  bore = cut hole(d: 10) on c.top through\n  key = cut box(3, 5, {h}) at {{x: 0, y: 4, z: {z}}}");
    assert_eq!(milled(&key(30.0, 100.0, -20.0)), [""; 0]);
    assert_eq!(milled(&key(50.0, 160.0, -50.0)), [""; 0], "long and narrow");
    assert_eq!(milled(&key(30.0, 20.0, 15.0)), ["W0760"], "a keyway that stops half-way");
    assert_eq!(milled("c = box(40, 40, h: 10)\n  p = cut box(20, 12, 60) at {x: 0, y: 0, z: -20}"), ["W0760"], "a square window");
}

/// A knurl's ridges are not the part's walls, and lettering and threads are not pockets: in a
/// component as in the part itself.
#[test]
fn textures_letters_and_threads_are_known_inside_a_component() {
    let knob = "c = cylinder(d: 30, h: 15)\n  k = cut knurl(pitch: 1.5, depth: 0.4) on c.side";
    let tag = "c = box(60, 30, h: 14)\n  t = cut text(\"AXE\", size: 12, depth: 1) on c.top at {x: 10, y: 0}\n  m = cut thread(M8, l: 14) on c.top at {x: -20, y: 0}";
    let within = |lines: &str| format!("component one() {{\n  {lines}\n}}\ncomponent two() {{\n  b = box(80, 60, h: 6)\n  i = add one() on b.top\n}}\n");
    for (lines, before) in [(knob, String::new()), ("w = one()", within(knob))] {
        let f = found("cast", "zamak3", lines, &before);
        assert!(f.iter().all(|x| x.0 == "W0770" && !x.1.contains("k.")), "{f:?}");
    }
    for (lines, before) in [(tag, String::new()), ("w = one()", within(tag)), ("w = two()", within(tag))] {
        assert_eq!(found("machined", "al6061", lines, &before), [], "{lines}");
    }
}
