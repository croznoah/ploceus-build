//! What agents given easy everyday prompts ran into (`agent-eval/round`), each a small part.

use ploceus_eval::{Model, evaluate};
use std::f64::consts::PI;

fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    ploceus_kernel::mass_props(p.body.as_ref().expect("body")).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert!(m.diags.is_empty(), "{src}\n{}", rendered(&m, src));
    m
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{a} != {b}");
}

/// A pocket in a hexagon, its corners sharp or rounded, leaves the same wall all round.
#[test]
fn a_pocket_follows_an_outline_with_rounded_corners() {
    let hex = |r: f64| {
        let at: Vec<String> = (0..6).map(|k| format!("[{:.9}, {:.9}, r: {r}]", 50.0 * (k as f64 * PI / 3.0).cos(), 50.0 * (k as f64 * PI / 3.0).sin())).collect();
        format!("part p material PLA {{\n  body = polygon({}, h: 20)\n  well = cut pocket(inset: 3, depth: 17) on body.top\n}}\ncheck min_wall(p) >= 2.99\n", at.join(", "))
    };
    // A regular hexagon of apothem `a` with corners of radius r.
    let area = |a: f64, r: f64| 2.0 * 3f64.sqrt() * (a * a - r * r) + PI * r * r;
    let a = 50.0 * 3f64.sqrt() / 2.0;
    for r in [9.0, 2.0] {
        let src = hex(r);
        let m = clean(&src);
        assert!(m.checks.iter().all(|c| c.pass == Some(true)), "r {r}: {:?}", m.checks.iter().map(|c| c.detail.clone()).collect::<Vec<_>>());
        let v = area(a, r) * 20.0 - area(a - 3.0, (r - 3.0f64).max(0.0)) * 17.0;
        assert!((volume(&m, "p") - v).abs() < 1e-3 * v, "r {r}: {} != {v}", volume(&m, "p"));
    }
}

/// The hole through the middle of a rounded plate is not the plate's outline.
#[test]
fn a_pocket_takes_the_outer_outline_not_a_holes() {
    let src = "part p material PLA {\n  body = rounded_box(60, 40, h: 20, r: 8)\n  slot = cut box(10, 10) on body.top through\n  tray = cut pocket(inset: 2, depth: 5) on body.top\n}\n";
    let m = clean(src);
    let rr = |w: f64, d: f64, r: f64| w * d - (4.0 - PI) * r * r;
    close(volume(&m, "p"), rr(60.0, 40.0, 8.0) * 20.0 - 100.0 * 20.0 - (rr(56.0, 36.0, 6.0) - 100.0) * 5.0);
}

/// Letters cut by coordinates alone take the same material as the same letters cut on the face:
/// not mirrored, and neither deeper nor shallower.
#[test]
fn text_cut_by_coordinates_reads_as_on_the_face() {
    let part = |line: &str| format!("part p material PLA {{\n  body = box(60, 24, h: 10)\n  tag = cut text(\"F7\", size: 12, {line}\n}}\n");
    let on = clean(&part("depth: 2) on body.top"));
    for line in ["h: 2) at {x: 0, y: 0, z: 8}", "h: 2) at {x: 0, y: 0, z: 8} along +z", "h: 2) at {x: 0, y: 0, z: 10} along -z"] {
        let m = clean(&part(line));
        close(volume(&m, "p"), volume(&on, "p"));
        let c = |m: &Model| ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).centroid;
        let (a, b) = (c(&m), c(&on));
        assert!((a - b).length() < 1e-6, "{line}: {a:?} is not {b:?}");
    }
}

/// A wood screw's hole by its size, in the ways people write it.
#[test]
fn a_hole_for_a_wood_screw() {
    let part = |hole: &str| format!("part p material PLA {{\n  body = box(40, 40, h: 10)\n  h = cut hole({hole}\n}}\n");
    let cut = |hole: &str| 16000.0 - volume(&clean(&part(hole)), "p");
    close(cut("4x20 wood screw) on body.top through"), PI * 2.25 * 2.25 * 10.0);
    close(cut("4 mm wood screw) on body.top through"), PI * 2.25 * 2.25 * 10.0);
    close(cut("4x20 wood screw clearance) on body.top through"), PI * 2.25 * 2.25 * 10.0);
    assert!(cut("4x20 wood screw countersunk) on body.top through") > PI * 2.25 * 2.25 * 10.0 + 30.0);
    assert!(cut("4x20 wood screw pilot, depth: 8) on body.top") < PI * 1.6 * 1.6 * 8.5);
}

#[test]
fn a_reference_named_like_a_product_is_told_what_to_write() {
    let src = "part die reference \"d4\" {\n  body = box(12, 12, h: 12)\n}\n";
    let m = evaluate(src);
    let told = rendered(&m, src);
    assert!(told.contains("a `reference` takes no name") && told.contains("bought \"d4\""), "{told}");
}

/// What is wrong with a feature written before the one that failed is not put down to that failure.
#[test]
fn a_problem_before_the_failure_is_not_blamed_on_it() {
    let src = "part p material PLA {\n  body = box(40, 40, h: 10)\n  miss = cut box(5, 5, h: 5) at {x: 80, y: 0, z: 0}\n  bad = fillet body.top.edges 30\n}\n";
    let m = evaluate(src);
    let told = ploceus_eval::digest(&m, src, "t.weave");
    assert!(told.contains("W0510") && told.contains("p.bad"), "{told}");
    assert!(!told.contains("may only come from"), "{told}");
}

/// A feature with no name inside a `for` is told the name it needs there, number and all.
#[test]
fn a_nameless_feature_in_a_loop_is_told_its_numbered_name() {
    let told = |head: &str| {
        let src = format!("part p material PLA {{\n  body = box(60, 40, h: 10)\n  {head} {{\n    cut hole(d: 3, depth: 2) on body.top at {{x: 10}}\n  }}\n}}\n");
        rendered(&evaluate(&src), &src)
    };
    assert!(told("for i in 1..2").contains("`opening[i] = cut …`"), "{}", told("for i in 1..2"));
    assert!(told("for i, w in [4, 9]").contains("`opening[i] = cut …`"));
    assert!(told("for w in [4, 9]").contains("count the passes with `for i, w in …`"), "{}", told("for w in [4, 9]"));
}

/// Where no size builds, no size is said to fit.
#[test]
fn a_chamfer_where_two_features_touch_says_so() {
    let src = "part p material PLA {\n  body = box(60, 40, h: 10)\n  wall = add box(60, 4, h: 10) on body.top at {y: -18}\n  well = cut cylinder(d: 20, h: 4) on body.top at {y: -6}\n  rim = chamfer edges(body.top, well) 0.8\n}\n";
    let mut m = evaluate(src);
    ploceus_eval::fixes::verify(&mut m, src, None, std::time::Duration::from_secs(20));
    let told = rendered(&m, src);
    assert!(!told.contains("just under") || !told.contains("do not build either"), "{told}");
}

/// The grooves round a grip are no hollows waiting for something; a slot for cards is.
#[test]
fn grip_grooves_are_no_hollows() {
    let part = |line: &str| format!("part p material PLA {{\n  body = cylinder(d: 40, h: 30)\n  {line}\n}}\n");
    let hollows = |src: &str| evaluate(src).notes.iter().any(|n| n.code == "N0101");
    assert!(!hollows(&part("flute = cut cylinder(d: 5, h: 25) at circle(12, d: 40, z: 8)")));
    assert!(hollows(&part("slot = cut box(24, 3, h: 20) on body.top")));
}

/// Lines repeated over a list that is itself made with a `for`.
#[test]
fn a_for_goes_through_a_list_made_with_a_for() {
    let holes = |list: &str, each: &str, at: &str| {
        let n = if list.contains("..n") { "param n = 3 in 1..9\n" } else { "" };
        let src = format!("{n}let xs = {list}\npart p material PLA {{\n  body = box(80, 40, h: 10)\n  for {each} in xs {{\n    s[i] = cut hole(d: 5) at {at} through\n  }}\n}}\n");
        let m = clean(&src);
        let c = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).centroid;
        (((32000.0 - volume(&m, "p")) / (PI * 6.25 * 10.0)).round() as i32, (c.x * 1000.0).round() / 1000.0)
    };
    let plain = holes("[-10, 6, 22]", "i, q", "{x: q, y: 0, z: 0}");
    assert_eq!(plain.0, 3);
    assert_eq!(holes("[for k in 1..n: (k - 2)*16 + 6]", "i, q", "{x: q, y: 0, z: 0}"), plain);
    assert_eq!(holes("[for i in 1..3: {x: (i - 2)*16 + 6, y: 0}]", "i, q", "{x: q.x, y: q.y, z: 0}"), plain);
    assert_eq!(holes("[for k in 0..3 if k != 2: k*10]", "i, q", "{x: q, y: 0, z: 0}").0, 3);
    assert_eq!(holes("[for a in 1..2, b in 1..2: [a*20 - 30, b*20 - 30]]", "i, q", "{x: q[1], y: q[2], z: 0}").0, 4);
    assert_eq!(holes("[30, for k in 1..2: k*10]", "i, q", "{x: q, y: 0, z: 0}").0, 3);
    let src = "let xs = row(3, 16)\npart p material PLA {\n  body = box(80, 40, h: 10)\n  for i, q in xs {\n    s[i] = cut hole(d: 5) on body.top at q through\n  }\n}\n";
    assert!(rendered(&evaluate(src), src).contains("at places[i]"));
}

#[test]
fn a_gap_of_at_least_nothing_is_no_check() {
    let src = |least: &str| format!("part a material PLA {{\n  body = box(20, 20, h: 10)\n}}\npart b material PLA {{\n  body = box(20, 20, h: 10) at {{x: 0, y: 0, z: 10}}\n}}\ncheck gap(a, b) >= {least}\n");
    assert!(rendered(&evaluate(&src("0")), &src("0")).contains("`check seated(a, b)`"));
    assert!(!evaluate(&src("0.2")).diags.iter().any(|d| d.code == "W0557"));
    // The fix is tried in the line's place, not beside it.
    let mut m = evaluate(&src("0"));
    ploceus_eval::fixes::verify(&mut m, &src("0"), None, std::time::Duration::from_secs(20));
    let fix = m.diags.iter().find(|d| d.code == "W0557").and_then(|d| d.fix.clone()).unwrap();
    assert!(fix.contains(&format!("`check seated(a, b)`{}", ploceus_eval::fixes::BUILDS)), "{fix}");
}

const PEG: &str = "part peg material PETG print: +z {\n  body = polygon([0, 1.9], [0, -11], [3, -11], [14, 1.9], h: 12) at {x: 0, y: 6, z: 0} along -y\n  pin = add cylinder(d: 4.8, h: 9) at {x: 1, y: 0, z: 0} along -x\n}\nfixed peg.pin.side\nrests peg.body.side(1)\nload 98 N on peg.body.side(4) toward -z\n";

/// A peg whose heel leans on the wall: the pin does not carry it all.
#[test]
fn a_heel_against_the_wall_is_no_bound_on_the_pin() {
    let note = |src: &str| evaluate(src).notes.iter().map(|n| n.text.clone()).filter(|t| t.starts_with("structural")).collect::<String>();
    assert!(!note(PEG).contains("safety factor at most 0."), "{}", note(PEG));
    let alone = PEG.replace("rests peg.body.side(1)\n", "");
    assert!(!note(&alone).is_empty());
}

/// The pin's stub stands half a millimetre over the ledge: it alone touches the bed.
#[test]
fn a_small_foot_says_what_stands_on_the_bed() {
    let src = PEG.replace("at {x: 1, y: 0, z: 0} along -x", "at {x: 1, y: 0, z: 0} along -x\n  flat = cut box(9, 6, h: 5) at {x: -4.5, y: 0, z: 1.9}\n  stub = add box(1, 1.4, h: 0.6) at {x: 0.5, y: 0, z: 1.8}");
    let m = evaluate(&src);
    let d = m.diags.iter().find(|d| d.code == "W0754").unwrap_or_else(|| panic!("{}", rendered(&m, &src)));
    assert!(d.message.contains("(`stub.top` alone touches it)"), "{}", d.message);
}

/// A cone round a straight bore is thinnest at its end, not past it.
#[test]
fn a_wall_that_thins_out_is_measured_where_it_ends() {
    let m = evaluate("part f material PETG {\n  body = revolve(polygon([15.5, 0], [17.1, 0], [17.5, 22], [15.5, 22]))\n}\ncheck min_wall(f) >= 1.7\n");
    let d = &m.checks[0].detail;
    let v: f64 = d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).unwrap().parse().unwrap();
    assert!((1.598..1.602).contains(&v), "{d}");
    let z: f64 = d.rsplit(", ").next().unwrap().split(')').next().unwrap().parse().unwrap();
    assert!(z >= 0.0, "{d}");
}

/// A hook held by its screws leans on the door with its back: `rests` on another of its faces, one
/// nothing is at and nothing presses on, is a miscounted side.
#[test]
fn rests_on_a_face_with_nothing_there() {
    let src = |side: &str, door: &str| {
        format!("{door}part hook material PETG {{\n  back = box(20, 6, h: 60) at {{x: 0, y: -3, z: 0}}\n  arm = add box(20, 40, h: 6) at {{x: 0, y: -26, z: 0}}\n  screw = cut cylinder(d: 5, h: 40) at {{x: 0, y: 10, z: 45}} along -y\n}}\nfixed hook.screw\nrests hook.{side}\nload 50 N on hook.arm.top toward -z\n")
    };
    let door = "part door reference {\n  slab = box(100, 30, h: 200) at {x: 0, y: 15, z: -50}\n}\n";
    let said = |s: String| evaluate(&s).diags.iter().find(|d| d.code == "W0642").map(|d| format!("{} | {}", d.message, d.fix.clone().unwrap_or_default()));
    let m = said(src("back.top", door)).expect("the top rests on nothing");
    assert!(m.contains("`door` lies against `hook.back.side(+y)`") && m.contains("`rests hook.back.side(+y)`"), "{m}");
    // The right face; and no door drawn, where nobody can tell.
    assert_eq!(said(src("back.side(+y)", door)), None);
    assert_eq!(said(src("back.top", "")), None);
    // Standing on a table that is not drawn, pressed down on it: fine, whatever else it touches.
    assert_eq!(said(src("arm.bottom", door)), None);
}

/// `polygon(for k in 0..4: [tip, dip])`: two points a turn, as well as one. And the outline grows past
/// its inner rounds, which end as sharp corners.
#[test]
fn star_from_two_points_a_turn_that_grows() {
    let star = |pts: &str, r: &str| {
        format!("let star = polygon({pts})\npart p material PLA {{\n  a = star(h: 5)\n}}\npart q material PLA {{\n  a = star(grow: 6.6, h: 5) at {{x: 200, y: 0, z: 0}}\n}}\n").replace("RR", r)
    };
    let two = star("for k in 0..4: [[40*sin(72*k), 40*cos(72*k), r: 2], [21*sin(72*k + 36), 21*cos(72*k + 36), r: RR]]", "3");
    let one = star("[for k in 0..4, j in 0..1: [[40, 21][j + 1]*sin(72*k + 36*j), [40, 21][j + 1]*cos(72*k + 36*j), r: [2, RR][j + 1]]]", "3");
    let sharp = star("for k in 0..4: [[40*sin(72*k), 40*cos(72*k), r: 2], [21*sin(72*k + 36), 21*cos(72*k + 36)]]", "3");
    let vol = |s: &str, k: usize| {
        let m = evaluate(s);
        assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{:?}", m.diags);
        ploceus_kernel::mass_props(m.parts[k].body.as_ref().unwrap()).volume
    };
    assert!((vol(&two, 0) - vol(&one, 0)).abs() < 1e-6);
    // An inner round of 3 is gone at 6.6: the same as one that was sharp to begin with.
    assert!((vol(&two, 1) - vol(&sharp, 1)).abs() < 1e-6, "{} {}", vol(&two, 1), vol(&sharp, 1));
}

/// A `let` outline with an error is one problem, not one more for each line that uses it.
#[test]
fn failed_outline_is_one_problem() {
    let m = evaluate("let s = polygon([0, 0], [10, 0, 1, 2], [5, 9])\npart p material PLA {\n  a = s(h: 5)\n  b = add s(grow: 1, h: 2)\n}\n");
    let e: Vec<&str> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| d.message.as_str()).collect();
    assert!(e.len() == 1 && e[0].contains("4 numbers"), "{e:?}");
}

/// The rim of a well by `edges(well.opening, well)`; a pair that does not meet says what does.
#[test]
fn edges_that_are_there() {
    let src = |sel: &str| format!("part cup material PLA {{\n  body = cylinder(d: 60, h: 40)\n  well = cut cylinder(d: 50, depth: 36) at {{x: 0, y: 0, z: 40}} along -z\n  lip = fillet {sel} 1\n}}\n");
    let vol = |sel: &str| {
        let m = evaluate(&src(sel));
        assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{sel}: {:?}", m.diags);
        ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
    };
    assert!((vol("edges(well.opening, well)") - vol("edges(body.top, well)")).abs() < 1e-9);
    let m = evaluate(&src("edges(well.side, body.bottom)"));
    let fix = m.diags.iter().find(|d| d.code == "E0532").and_then(|d| d.fix.clone()).unwrap();
    assert!(fix.contains("`edges(body.top, well.side)` near") && fix.contains("40)"), "{fix}");
}

/// A twist or a bend whose param is at 0 leaves the part as it is.
#[test]
fn twist_of_nothing() {
    let src = |f: &str| format!("param turn = 0 in 0..90\npart p material PLA {{\n  a = box(20, 10, h: 40)\n  t = {f}\n  c = chamfer a.top.edges 1\n}}\n");
    for f in ["twist(turn, along: +z)", "twist(turn deg, along: +z)", "bend(turn, along: +z, toward: +x)"] {
        let m = evaluate(&src(f));
        assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{f}: {:?}", m.diags);
    }
}

/// `side(-z)` of an outline is the side that looks that way; of a hook with two, a load on both says so.
#[test]
fn sides_by_the_way_they_look() {
    let src = |on: &str| format!("part b material PETG {{\n  band = stroke([40, 3], [-6, 3], [-6, -40], [30, -40], w: 6, r: 8, h: 20) along +y\n}}\nfixed b.band.side(-x)\nload 10 N on b.band.{on} toward -z\n");
    let said = |on: &str| evaluate(&src(on)).diags.into_iter().filter(|d| d.severity == ploceus_lang::Severity::Error || d.code == "W0639").collect::<Vec<_>>();
    let e = said("side(+z)");
    assert!(e.len() == 1 && e[0].code == "W0639" && e[0].message.contains("2 faces"), "{e:?}");
    assert!(e[0].fix.as_ref().unwrap().contains("`b.band.side(1)` (at z 6)"), "{e:?}");
    assert!(said("side(+z) within z 5..7").is_empty() && said("side(1)").is_empty(), "{:?}", said("side(+z) within z 5..7"));
}

/// `with: pin` for `pin[1]`, `pin[2]`, …: all of them.
#[test]
fn a_family_by_its_bare_name() {
    let src = |with: &str| format!("part stand material PETG {{\n  body = box(60, 30, h: 20)\n}}\nfor i in 1..3 {{\n  part pin[i] reference material steel {{\n    rod = cylinder(d: 6, h: 80) at {{x: i*15 - 30, y: 8, z: 20}}\n  }}\n}}\ncheck tip_angle(stand, with: {with}) >= 1\n");
    let said = |with: &str| evaluate(&src(with)).checks.iter().map(|c| c.detail.clone()).collect::<Vec<_>>();
    let (all, none) = (said("[pin[1], pin[2], pin[3]]"), said("pin[2]"));
    let bare = said("pin");
    let deg = |s: &[String]| s[0].split(" is ").nth(1).unwrap().to_string();
    assert_eq!(deg(&bare), deg(&all), "{bare:?} {all:?}");
    assert_ne!(deg(&bare), deg(&none));
}

/// A round along a curved side that meets the next face off square runs on up to that face: no
/// flat end short of it, which leaves a sliver standing against the face.
#[test]
fn round_of_a_curved_side_ends_on_a_slanted_face() {
    for (side, r) in [("[0, 0], spline([-4, -12]), [-6, -30], [20, -30], [18, 0]", 1.5), ("[0, 0], spline([-4, -12]), [-6, -30], [20, -30], [18, 0]", 3.0), ("[0, 0], spline([3, -12]), [10, -30], [30, -30], [30, 0]", 3.0)] {
        for kind in ["fillet", "chamfer"] {
            let m = evaluate(&format!("part h material PETG {{\n  bow = polygon({side}, h: 16)\n  r = {kind} edges([bow.top, bow.bottom], bow.side(1)) {r}\n}}\n"));
            assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{kind} {r}: {:?}", m.diags);
            let b = m.parts[0].body.as_ref().unwrap();
            // (Two rounds, and the six faces less none: a flat end would be one more face each.)
            let of_r: Vec<String> = b.faces.iter().filter(|f| f.tag.feature == "r").map(|f| f.tag.to_string()).collect();
            assert_eq!(of_r.len(), 2, "{kind} {r}: {of_r:?}");
        }
    }
}

/// Where water stands is told where the design asks how much stays, not of a part checked to hold it or never asked about.
#[test]
fn a_dish_meant_to_hold_water() {
    let src = |c: &str| format!("part dish material PETG {{\n  body = cylinder(d: 90, h: 12)\n  well = cut cylinder(d: 84, depth: 9) on body.top\n}}\n{c}\n");
    let told = |c: &str| evaluate(&src(c)).notes.iter().any(|n| n.to_string().contains("left out in the wet"));
    assert!(!told("") && !told("check water_held(dish) >= 15 ml") && told("check water_held(dish) <= 90 ml"));
}

/// Rounds the kernel refused though nothing about the shape stops them: a twisted square's rim, a
/// loft from a rounded rectangle to a circle (its sides meet without a crease), the outlines of a
/// drop's top and bottom in one line, and the rim of a wedge that is drawn to a tip.
#[test]
fn rounds_that_were_refused() {
    let rect_to_circle = "loft(rect(60, 40, r: 8), circle(d: 36), at: [0, 50])";
    let drop = "polygon([0, -30], spline([14, -10], [16, 8], [0, 22], [-16, 8], [-14, -10]), h: 14)";
    for lines in [
        "body = box(30, 30, h: 60)\n  turn = twist(60, along: +z)\n  r = fillet body.top.edges 3".to_string(),
        "body = box(30, 30, h: 60)\n  turn = twist(120, along: +z)\n  r = fillet edges(body.top, body.side(+x)) 1".to_string(),
        format!("body = {rect_to_circle}\n  r = fillet body.top.edges 2\n  f = fillet body.bottom.edges 3"),
        format!("body = {drop}\n  r = chamfer edges([body.top, body.bottom]) 1"),
        "body = polygon([0, 0], [60, 0], [60, 12], h: 14)\n  r = fillet body.top.edges 1".to_string(),
    ] {
        let m = evaluate(&format!("part p material PLA {{\n  {lines}\n}}\n"));
        assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{lines}: {:?}", m.diags);
        assert!(ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap()).problems.iter().all(|p| p.size.is_some()), "{lines}");
    }
}

/// A handle's foot refused over a wall that is not there (a face measured against itself across a
/// sliver of its own mesh), and a vase's whose widest place lies on the seam of its round side (its
/// box fell short of it, so the next round seemed to reach outside the part).
#[test]
fn rounds_refused_for_what_is_not_there() {
    for lines in [
        "plate = rounded_box(110, 30, h: 5, r: 5)\n  grip = add sweep(circle(d: 10), along: path([-35, 0, 4], [-35, 0, 35], [35, 0, 35], [35, 0, 4], r: 12))\n  foot = fillet edges(grip, plate.top) 2.5",
        "body = loft(circle(d: 60), circle(d: 90), circle(d: 40), at: [0, 60, 130])\n  rim = fillet body.top.edges 3\n  foot = chamfer body.bottom.edges 3",
    ] {
        let m = evaluate(&format!("part p material PLA {{\n  {lines}\n}}\n"));
        assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{lines}: {:?}", m.diags);
    }
}

/// Near misses that are told how the thing is written.
#[test]
fn near_misses_say_what_to_write() {
    for (src, code, fix) in [
        ("part p material PLA {\n  body = box(40, 30, h: 20)\n  i = shell(2, open: body.top)\n}\n", "E0102", "shell body.top 2"),
        ("part p material PLA {\n  body = box(40, 30, h: 20)\n  i = shell 2 open body.top\n}\n", "E0102", "shell body.top 2"),
        ("part p material PLA {\n  param wall = 2\n  body = box(40, 30, h: 20)\n}\n", "E0101", "above the part"),
        ("part p material PLA {\n  body = box(40, 30, h: 20)\n  load 5 N on p.body.top toward -z\n}\n", "E0101", "below the part"),
        ("part p material PLA {\n  body = cylinder(d: 60, h: 50)\n  peg = add cylinder(d: 6, h: 9) on body.side(+y)\n}\n", "E0514", "{angle: 90, z: 10}"),
        ("part p material PLA {\n  body = star(5, d: 60, h: 8)\n}\n", "E0316", "two radii in turn"),
        ("part p material PLA {\n  body = box(40, 30, h: 20)\n  h = cut hole(d: 3) on body.top within x 0..5 through\n}\n", "E0106", "by its number"),
    ] {
        let m = evaluate(src);
        let d = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("{src}: {:?}", m.diags));
        assert!(d.fix.as_ref().is_some_and(|f| f.contains(fix)), "{src}: {d:?}");
    }
}

/// Every face is named after something in the design: a shape the kernel made on the way to a round
/// or a hollow leaves no name of its own (a check's answer named `trim.bottom`).
#[test]
fn faces_are_named_after_what_is_in_the_design() {
    for lines in [
        "plate = box(60, 6, h: 45) at {x: 0, y: 0, z: 0}\n  hook = add stroke([0, 13], [-20, 27], [-27, 40], w: 7, h: 10) at {x: -5, y: -3, z: 0} along +x\n  root = fillet edges(plate, hook) 2",
        "plate = rounded_box(60, 40, h: 6, r: 6)\n  hook = add stroke([0, 0], [20, 14], [27, 27], w: 7, h: 10) at {x: 0, y: 5, z: 3} along -y\n  root = fillet edges(plate.top, hook) 2",
        "body = box(40, 40, h: 20)\n  lug = add box(12, 12, h: 10) on body.top at {x: 14, y: 14}\n  root = fillet edges(body.top, lug) 2\n  soft = fillet outside 1",
        "body = cylinder(d: 50, h: 30)\n  notch = cut box(12, 60, h: 12) at {x: 0, y: 0, z: 18}\n  ease = fillet outside 1",
        "body = polygon([0, 0], [40, 0], [50, 30], [10, 40], h: 20)\n  soft = fillet body.top.edges 3\n  hollow = shell body.bottom 2",
        "body = box(30, 30, h: 60)\n  turn = twist(60, along: +z)\n  r = fillet body.top.edges 3\n  hollow = shell body.bottom 2",
    ] {
        let m = evaluate(&format!("part p material PLA {{\n  {lines}\n}}\n"));
        let b = m.parts[0].body.as_ref().unwrap_or_else(|| panic!("{lines}: {:?}", m.diags));
        let stray: Vec<String> = b.faces.iter().filter(|f| !lines.contains(&format!("{} = ", f.tag.feature))).map(|f| f.tag.to_string()).collect();
        assert!(stray.is_empty(), "{lines}: {stray:?}");
    }
}

/// Radii that do not fit are all told at once, each with what does fit; and what is told fits.
#[test]
fn radii_that_do_not_fit_say_what_does() {
    let part = |pts: &str| format!("part p material PLA {{\n  b = polygon({pts}, h: 5)\n}}\n");
    let m = evaluate(&part("[0, 0, r: 3], [20, 0, r: 3], [20, 4, r: 3], [0, 4, r: 1.5]"));
    let d = m.diags.iter().find(|d| d.code == "E0341").expect("E0341");
    for has in ["points 2 and 3", "r: 2 at both does", "points 4 and 1", "r: 1.33 and r: 2.66 do"] {
        assert!(d.message.contains(has), "{has}: {}", d.message);
    }
    clean(&part("[0, 0, r: 2.66], [20, 0, r: 1.3], [20, 4, r: 2], [0, 4, r: 1.33]"));
}

/// A `param` or `let` may be named like a shape or a helper the language only calls.
#[test]
fn a_value_named_like_a_shape() {
    let m = clean("let plate = 6\nlet hole = 5\nparam size = 40 in 30..60\nlet row = 12\npart p material PLA {\n  base = box(size, size, h: plate)\n  h = cut hole(d: hole) on base.top at row(2, pitch: row) through\n}\n");
    close(volume(&m, "p"), 40.0 * 40.0 * 6.0 - 2.0 * PI * 2.5 * 2.5 * 6.0);
    let m = clean("let plate = polygon([0, 0], [40, 0], [40, 30], [0, 20])\npart p material PLA {\n  base = plate(h: 5)\n}\n");
    close(volume(&m, "p"), 40.0 * 25.0 * 5.0);
    let m = evaluate("let x = 6\npart p material PLA {\n  base = box(20, 20, h: 6)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0202"), "{:?}", m.diags);
}

/// A round core printed on its side between two walls is a bridge as long as the gap between them,
/// up to what the printer spans; with nothing at one end it hangs.
#[test]
fn a_round_core_between_two_walls_is_a_bridge() {
    let spool = |gap: f64, far: bool, more: &str| {
        let b = if far { "\n  b = add box(40, 40, h: 2) on hub.top" } else { "" };
        evaluate(&format!("part p material PLA print: -x {{\n  a = box(40, 40, h: 2)\n  hub = add cylinder(d: 24, h: {gap}) on a.top{b}{more}\n}}\n"))
    };
    let hangs = |m: &Model| m.diags.iter().any(|d| d.code == "W0751");
    assert!(!hangs(&spool(6.0, true, "")));
    assert!(!hangs(&spool(6.0, true, "\n  root = fillet [edges(a.top, hub), edges(b.bottom, hub)] 1")));
    assert!(hangs(&spool(30.0, true, "")));
    assert!(hangs(&spool(6.0, false, "")));
}

/// Screws into a wall that is not drawn are not "too short" for the board screwed to the same part.
#[test]
fn screws_into_the_wall_beside_a_drawn_board() {
    let src = |note: &str| format!(
        "part board reference {{\n  b = box(80, 80, h: 18) at {{x: 0, y: -40, z: 46}}\n}}\npart p material PLA {{\n  back = box(40, 6, h: 40) at {{x: 0, y: -3, z: 0}}\n  arm = add box(40, 60, h: 6) at {{x: 0, y: -30, z: 40}}\n  w = cut hole(5x50 wood screw countersunk) on back.side(-y) at {{x: 0, z: 20}} through\n  s = cut hole(4x20 wood screw) on arm.bottom at {{x: 0, y: -45}} through\n}}\nhardware 5x50 wood screw x1 at p.w \"{note}\"\nhardware 4x20 wood screw x1 at p.s \"up into the shelf\"\n"
    );
    let short = |note: &str| {
        let m = evaluate(&src(note));
        assert!(m.diags.iter().all(|d| d.code.starts_with('W')), "{:?}", m.diags);
        m.diags.iter().any(|d| d.code == "W0730" && d.message.contains("too short"))
    };
    assert!(!short("into wall plugs"));
    assert!(short("from behind"));
}

/// Slots named `eyes` and `mouths` are no figure's.
#[test]
fn mouths_of_slots_are_no_face() {
    let m = evaluate("part p material PLA {\n  body = box(40, 30, h: 6)\n  eyes = cut hole(d: 3) on body.top at [{x: -8, y: 0}, {x: 8, y: 0}] through\n  mouths = cut box(2, 20, h: 10) at [{x: -8, y: 10, z: -1}, {x: 8, y: 10, z: -1}]\n}\n");
    assert!(!m.diags.iter().any(|d| d.code == "W0599"), "{:?}", m.diags);
}

/// A round refused at one edge of several says how to take the others alone, where that builds.
#[test]
fn a_round_refused_at_one_edge_offers_the_rest() {
    let src = |pick: &str| format!("part p material PETG {{\n  l = polygon([0, 0], [0, 110], [-138, 110], [-138, 104, r: 2], [-6, 104, r: 8], [-6, 0, r: 2], h: 35)\n  web = add polygon([-1, 4], [-1, 109], [-134, 109], [-134, 99, r: 4], [-11, 4, r: 4], h: 5) at {{x: 0, y: 0, z: 0}}\n  inner = fillet edges({pick}, l) 2.5\n}}\n");
    let m = evaluate(&src("web"));
    let d = m.diags.iter().find(|d| d.code == "E0520").expect("E0520");
    assert!(d.fix.as_ref().is_some_and(|f| f.contains("fillet edges(web.top, l) 2.5")), "{d:?}");
    clean(&src("web.top"));
}

/// `twist(turn deg)` is `twist((turn) deg)`: a param and its unit.
#[test]
fn a_param_with_its_unit_behind_it() {
    let m = clean("param turn = 90 in 40..140\nparam w = 3\npart p material PLA {\n  b = box(20, w cm, h: 60)\n  t = twist(turn deg, along: +z)\n}\n");
    let v = volume(&m, "p");
    assert!((v - 20.0 * 30.0 * 60.0).abs() < 1.0, "{v}");
}

/// The rim of a leaning wall rounded: the part is less wide than drawn, and its line says so.
#[test]
fn a_round_that_takes_off_the_overall_size_says_so() {
    let line = |edge: &str| {
        let m = clean(&format!("part p material PLA {{\n  b = loft(rect(60, 40), rect(80, 60), h: 20)\n  r = fillet b.{edge}.edges 2\n}}\n"));
        m.parts[0].features.iter().find(|f| f.name == "r").expect("r").summary.clone()
    };
    assert!(line("top").contains("from 80 to 7"), "{}", line("top"));
    assert!(!line("bottom").contains("overall"), "{}", line("bottom"));
}

/// The bed a check names is the bed: no other is assumed beside it.
#[test]
fn the_bed_of_a_check_is_the_bed() {
    let src = |c: &str| format!("part p material PLA {{\n  b = box(240, 240, h: 10)\n}}\n{c}\n");
    let assumed = |c: &str| evaluate(&src(c)).diags.iter().any(|d| d.code == "W0630");
    assert!(assumed("check single_solid(p)"));
    assert!(!assumed("check fits_bed(p, bed: size(256, 256, 256))"));
    assert!(!assumed("check fits_bed(bed: size(256, 256, 256))"));
}

/// Water that only the table under a hole would keep in is not standing water.
#[test]
fn the_table_is_no_plug() {
    let cup = |hole: &str| {
        let src = format!("design wash_cup\npart p material PLA {{\n  b = cylinder(d: 60, h: 40)\n  w = cut cylinder(d: 54, h: 40) at {{x: 0, y: 0, z: 3}}{hole}\n}}\n");
        ploceus_eval::digest(&clean(&src), &src, "t.weave").contains("ml of water (")
    };
    assert!(cup(""));
    assert!(!cup("\n  h = cut cylinder(d: 40, h: 10) at {x: 0, y: 0, z: -1}"));
}

/// An oval dish hollowed by `shell` takes a round at its rim and at its floor: the inside wall, fitted
/// in pieces, is as smooth where they meet as the outside is.
#[test]
fn an_oval_shell_is_smooth_enough_to_round() {
    for (body, floor) in [
        ("b = ellipse(60, 40, h: 30)", 3.0),
        ("b = loft(ellipse(80, 110), ellipse(96, 126), h: 16)", 3.0),
        ("b = spline([0, -50], [40, -10], [25, 40], [-25, 40], [-40, -10], h: 20)", 2.0),
    ] {
        clean(&format!("part p material PLA {{\n  {body}\n  s = shell b.top 2.5\n  f = fillet s.floor.edges {floor}\n  r = fillet b.top.edges 0.8\n}}\n"));
    }
}

/// Four feet under one stand carry it together: no foot is said to fall over with all of it on top. One
/// foot off its middle is still told of. Like parts and like screws are one entry each in the parts list.
#[test]
fn feet_share_what_stands_on_them() {
    let feet = |at: &[(i32, i32)]| {
        let mut s = String::from("part stand reference {\n  top = box(200, 160, h: 6) at {x: 0, y: 0, z: 12}\n}\n");
        for (k, (x, y)) in at.iter().enumerate() {
            s += &format!("part foot{k} material TPU {{\n  b = cylinder(d: 20, h: 12) at {{x: {x}, y: {y}, z: 0}}\n}}\n");
        }
        s
    };
    let four = clean(&feet(&[(-80, -60), (80, -60), (-80, 60), (80, 60)]));
    assert!(!four.notes.iter().any(|n| n.contains("stability:")), "{:?}", four.notes);
    assert!(four.notes.iter().any(|n| n.contains("make foot0, foot1, foot2, foot3 (each ")), "{:?}", four.notes);
    let side = clean(&feet(&[(60, -60), (60, 60)]));
    let told: Vec<_> = side.notes.iter().filter(|n| n.contains("stability:")).collect();
    assert!(told.len() == 1 && told[0].contains("`foot0`, `foot1` with `stand` on them falls over"), "{:?}", side.notes);
}

/// A bead round a rim is as deep as it reaches in, not √2 times that where the axes cross it aslant.
#[test]
fn a_bead_all_round_is_as_deep_as_it_reaches() {
    let m = clean(
        "part can reference {\n  b = revolve(polygon([0, 0], [35, 0], [35, 97], [36, 97], [36, 100], [0, 100]))\n}\npart lid material TPU {\n  s = revolve(polygon([0, 100], [36.1, 100], [36.1, 96.9], [35.4, 96.2], [35.4, 95.6], [36.7, 94], [38, 94], [38, 102], [0, 102]))\n}\nassembly {\n  lid slide +z range [0, 30] \"off\"\n}\n",
    );
    let n = m.notes.iter().find(|n| n.contains("snaps past")).expect("a snap");
    assert!(n.contains("passes through 0.6 mm"), "{n}");
}

/// A part named inside itself is told which of its own features to name.
#[test]
fn a_part_that_names_itself_is_told_its_features() {
    let src = "part lid material PLA {\n  plate = box(40, 40, h: 3)\n  tab = add box(10, 10, h: 3) at {x: 22, y: 0, z: 0}\n  soft = chamfer edges(lid.top) 0.5\n}\n";
    let d = rendered(&evaluate(src), src);
    assert!(d.contains("`plate.top` (so far: `plate`, `tab`)") && d.contains("edges(plate.top, [plate, …])"), "{d}");
}

/// A funnel that covers the whole end of a tube is as firm as the tube: no "it snaps off there".
#[test]
fn what_covers_a_whole_end_is_no_sliver() {
    clean("part p material PLA {\n  a = tube(d: 40, id: 35, h: 30)\n  m = add cylinder(d: 50, h: 30) on a.top\n  i = cut cylinder(d: 45, depth: 27) on m.top\n  j = cut cylinder(d: 35, h: 90) at {x: 0, y: 0, z: -5}\n}\n");
}

/// `pitch:` in a `grid` is the step both ways.
#[test]
fn a_grid_takes_a_pitch() {
    let v = |s: &str| ploceus_kernel::mass_props(clean(&format!("part p material PLA {{\n  b = box(80, 60, h: 5)\n  h = cut hole(d: 5) on b.top at {s} through\n}}\n")).parts[0].body.as_ref().unwrap()).volume;
    close(v("grid(4, 3, pitch: 16)"), v("grid(4, 3, 16, 16)"));
}

/// The inside of a hollowed leaf ends at its rim: a spot between the rim and the chord it is walked by
/// is not on it, and made the part 0.01 mm too tall to be right.
#[test]
fn a_hollowed_leaf_is_as_tall_as_it_is() {
    for wall in [2.0, 2.4] {
        let m = clean(&format!("part p material PLA {{\n  b = loft(spline([0,-40],[22,-12],[16,20],[0,45],[-16,20],[-22,-12]), spline([0,-52],[32,-15],[24,26],[0,58],[-24,26],[-32,-15]), h: 16)\n  s = shell b.top {wall}\n}}\n"));
        close(m.parts[0].body.as_ref().unwrap().bounds().unwrap().1.z, 16.0);
    }
}

/// A hollowed pot that runs from a rounded square to a circle, or swells between, takes a round at its rim.
#[test]
fn a_square_to_round_pot_takes_a_rim_round() {
    for body in ["loft(rect(60, 60, r: 8), circle(d: 90), h: 30)", "loft(rect(50, 50, r: 6), rect(80, 80, r: 12), rect(60, 60, r: 8), h: 90)"] {
        clean(&format!("part p material PLA {{\n  b = {body}\n  s = shell b.top 3\n  r = fillet b.top.edges 1\n}}\n"));
    }
}

/// Asked for a side that is not there, an outline says where each of its numbered sides is, and
/// guesses at no other number.
#[test]
fn numbered_sides_say_where_they_are() {
    let of = |src: &str| rendered(&evaluate(src), src);
    let d = of("part p material PLA {\n  b = polygon([-40, 0], [-40, -20], [0, -30], [40, -20], [40, 0], h: 12)\n  h = cut hole(d: 3) on b.side(14) at {x: 0, z: 6}\n}\n");
    assert!(!d.contains("did you mean") && d.contains("side(5) (faces +y, y 0)"), "{d}");
    let d = of("part p material PLA {\n  c = revolve(polygon([0, 0], [20, 0], [20, 10], [12, 10], [12, 3], [0, 3]))\n  e = fillet edges(c.side, c.top) 1\n}\n");
    assert!(d.contains("side(2) (round, r 20, faces out)") && d.contains("side(4) (round, r 12, faces in, z 3..10)"), "{d}");
}

/// A pot that lies flat on its own drain holes keeps its water, and the check says that is why;
/// a plain cup is not told so.
#[test]
fn water_over_shut_holes_says_so() {
    let of = |cut: &str| {
        let src = format!("part pot material PLA {{\n  b = cylinder(d: 60, h: 50)\n  s = shell b.top 2.4\n{cut}}}\ncheck water_held(pot) <= 1 ml\n");
        rendered(&evaluate(&src), &src) + &ploceus_eval::digest(&evaluate(&src), &src, "t.weave")
    };
    let d = of("  d = cut hole(d: 6) on b.bottom at circle(4, d: 30) through\n");
    assert!(d.contains("all of it stands over holes right through the part"), "{d}");
    assert!(!of("").contains("stands over holes"));
}

/// The round where a hollowed pot's floor meets its walls, from one rounded outline to another:
/// flat sides and corners run into each other, and so does what rounds them.
#[test]
fn a_tapered_pots_floor_takes_a_round() {
    for (v, r) in [("rect(58, 58, r: 8), rect(80, 80, r: 12), h: 70", 3), ("rect(80, 80, r: 12), rect(60, 60, r: 9), h: 90", 4)] {
        let src = format!("part p material PLA {{\n  b = loft({v})\n  s = shell b.top 2.6\n  f = fillet s.floor.edges {r}\n}}\n");
        let d = rendered(&evaluate(&src), &src);
        assert!(!d.contains("error["), "{v}: {d}");
    }
}

/// Sizes and heights of one face; the way a D-shaped hole's flat came out.
#[test]
fn a_face_is_measured_and_a_flat_says_its_way() {
    let src = "part p material PLA {\n  b = box(40, 30, h: 20)\n  c = cut pocket(inset: 4, depth: 15) on b.top\n  d = cut hole(d: 6, flat: 4.5, depth: 3) on b.bottom\n}\ncheck top(p.c.floor) <= 5.01 mm\ncheck width(p.c.floor) >= 31.9 mm\n";
    let m = evaluate(src);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| c.detail.clone()).collect::<Vec<_>>());
    assert!(ploceus_eval::digest(&m, src, "t.weave").contains("(flat 1.5 from centre, toward -y)"));
}

/// Cards leaning in a slot drawn leaning come out along it: neither locked in nor a snap.
#[test]
fn what_leans_in_a_slot_comes_out_along_it() {
    let src = "let s = sin(15)\nlet c = cos(15)\npart holder material PLA {\n  body = box(93, 44, h: 34)\n  slot_c = cut polygon([-8, 5], [12, 5 - 20*s/c], [12 + 90*s, 5 - 20*s/c + 90*c], [-8 + 90*s, 5 + 90*c], h: 87) at {x: -43.5, y: 0, z: 0} along +x\n}\npart cards reference {\n  pile = polygon([-7.8 + 0.3*s, 5.3], [11.6 + 0.3*s, 5.3 - 19.4*s/c], [11.6 + 50*s, 5 - 19.4*s/c + 50*c], [-7.8 + 50*s, 5 + 50*c], h: 85) at {x: -42.5, y: 0, z: 0} along +x\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(!m.diags.iter().any(|d| matches!(d.code, "W0577" | "W0585")), "{}", rendered(&m, src));
}

/// A round at the top of leaning walls takes the corners with it: no thin horn stands there,
/// at the walls' own corners or where a groove runs out through the rim.
#[test]
fn rounds_on_leaning_walls_leave_no_horns() {
    let groove = "  g = cut box(2, 40, depth: 0.8) on b.top at {x: 0, y: 20}\n";
    for (body, extra, edges, faces) in [
        ("box(30, 20, h: 18) draft 5", "", "b.top.edges", 10),
        ("box(30, 20, h: 18) draft 5", "", "edges(b.top, b.side(+x))", 7),
        ("box(30, 20, h: 18) draft 5", "", "b.edges", 18),
        ("loft(rect(40, 30), rect(34, 18), h: 18)", "", "b.top.edges", 10),
        ("cone(d1: 34, d2: 30, h: 18)", groove, "edges(b.top, b)", 11),
        ("box(13, 30, h: 18) draft 5", groove, "edges(b.top, b)", 17),
        // (And none left open where a leaning pocket's floor is filled.)
        ("box(60, 50, h: 20)", "  g = cut box(40, 30, depth: 14) on b.top draft 8\n", "g.floor.edges", 15),
        ("loft(rect(60, 50), rect(70, 60), h: 30)", "  g = shell b.top 3\n", "g.floor.edges", 15),
    ] {
        for kind in ["fillet", "chamfer"] {
            let src = format!("part p material PLA {{\n  b = {body}\n{extra}  r = {kind} {edges} 1.5\n}}\n");
            let m = evaluate(&src);
            assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
            assert_eq!(m.parts[0].body.as_ref().unwrap().faces.len(), faces, "{src}");
        }
    }
}

/// A side the outline names keeps its name in every copy a `repeat` makes: to hold, to place on
/// and to pick edges by.
#[test]
fn a_named_side_keeps_its_name_in_every_copy() {
    let src = "part f material PLA {\n  body = tube(od: 40, id: 34, h: 60)\n  rib = add polygon([18, 12], foot: [18, 5], [30, 5], [40, 50], [18, 50], h: 3) at {x: 0, y: 1.5, z: 0} along -y repeat 4 around z\n  a = add box(6, 3, h: 4) on rib.side(foot)\n  s = fillet edges(rib.side(foot), rib.top) 0.5\n}\nfixed f.rib.side(foot)\nload 30 N on f.body.top toward -z\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(m.parts[0].features[2].summary.contains("x4"), "{}", m.parts[0].features[2].summary);
}

/// A round whose edges leave out the feet of the upright rounds between them ends flat on each
/// side of every corner: said, with the edges to add.
#[test]
fn a_round_that_skips_the_corners_says_so() {
    let part = |foot: &str| format!("part p material PLA {{\n  b = box(60, 50, h: 6)\n  w = add box(30, 20, h: 20) on b.top\n  c = fillet w.edges(along: z) 3\n  {foot}\n}}\n");
    let src = part("t = fillet edges(b.top, w) 2");
    let m = evaluate(&src);
    let d = m.diags.iter().find(|d| d.code == "W0533").unwrap_or_else(|| panic!("{}", rendered(&m, &src)));
    assert!(d.message.contains("at 4 places along b.top"), "{}", d.message);
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("`fillet edges(b.top, [w, c])`, at the same size")), "{:?}", d.fix);
    for whole in ["t = fillet edges(b.top, [w, c]) 2", "t = fillet edges(b.top, w.side(+x)) 2"] {
        let src = part(whole);
        let m = evaluate(&src);
        assert!(m.diags.iter().all(|d| d.code != "W0533"), "{}", rendered(&m, &src));
    }
}

/// A finger standing up from a held floor carries its load down to its own root, across the
/// layers, however far off the middle of that floor is.
#[test]
fn a_finger_on_a_held_floor_is_loaded_across_the_layers() {
    let src = "part p material PLA {\n  b = cylinder(d: 60, h: 2)\n  f = add box(1.5, 8, h: 10) at {x: 25, y: 0, z: 1.5}\n}\nfixed p.b.bottom\nload 2 N on p.f.side(+x) toward -x\n";
    let m = evaluate(src);
    let n = m.notes.iter().find(|n| n.code == "N0604").expect("a print note");
    assert!(n.text.contains("crosses the layers") && !n.text.contains("strong way"), "{}", n.text);
}

/// `edges(a, b)` of two things whose tops are flush takes where they meet, not the outside edges
/// along the top they share, whatever shape `b` is.
#[test]
fn flush_shapes_meet_only_in_their_inside_corners() {
    for y in ["10", "8.5"] {
        let src = format!("part p material PETG {{\n  a = box(20, 20, h: 3)\n  b = add revolve(polygon([5, 0], [7, 0], [7, 3], [5, 3]), angle: 180, start: 0) at {{x: 0, y: {y}, z: 0}}\n  r = fillet edges(a, b) 0.6\n}}\n");
        let m = evaluate(&src);
        assert!(m.diags.is_empty(), "{}", rendered(&m, &src));
        assert!(m.parts[0].features[2].summary.contains("on 4 edges"), "{}", m.parts[0].features[2].summary);
    }
}

/// A part may start with a loop: its first pass makes the body, the others are added.
#[test]
fn a_part_may_start_with_a_loop() {
    let src = "part p material PLA {\n  for i in 1..3 { a[i] = add box(10, 10, h: 3) at {x: 8*i, y: 0, z: 0} }\n}\ncheck single_solid(p)\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!((m.parts[0].mass_props().unwrap().volume - 26.0 * 30.0).abs() < 1e-6);
}

/// The rim of a slanted top over rounded upright corners takes a bevel: beside the seam of a
/// corner's cylinder one side of the tool's wedge came out a turn off, and no such top was built.
#[test]
fn a_slanted_top_over_rounded_corners_is_bevelled() {
    let part = |blend: &str| format!("part p material PLA {{\n  a = rounded_box(40, 30, h: 50, r: 6)\n  s = cut polygon([-40, 20], [40, 40], [40, 80], [-40, 80], h: 80) at {{x: 0, y: -40, z: 0}} along +y\n  {blend}\n}}\n");
    let volume = |blend: &str| {
        let src = part(blend);
        let m = evaluate(&src);
        assert!(m.diags.is_empty(), "{}", rendered(&m, &src));
        m.parts[0].mass_props().unwrap().volume
    };
    let sharp = volume("");
    let took = |r: f64| (sharp - volume(&format!("c = chamfer edges(s, a) {r}"))) / (r * r);
    // As its size goes down, half the rim's length for each square of it, over the slant.
    let (one, half) = (took(1.0), took(0.5));
    assert!((half - one).abs() < 0.02 * one && one > 60.0 && one < 70.0, "{one} {half}");
}

/// A wall is as thick as it is drawn, whatever rounds its rim: from inside, the nearest point of
/// that round is up on its crest.
#[test]
fn a_rounded_rim_does_not_thin_its_wall() {
    for r in [0.6, 1.0, 1.1] {
        let src = format!("part p material PLA {{\n  a = rounded_box(60, 40, h: 30, r: 8)\n  w = cut rounded_box(55.2, 35.2, h: 40, r: 5.6) at {{x: 0, y: 0, z: 3}}\n  c = fillet a.top.edges {r}\n}}\ncheck min_wall(p) >= 2.399\n");
        let m = evaluate(&src);
        assert_eq!(m.checks[0].pass, Some(true), "{r}: {}", m.checks[0].detail);
    }
    // A thin spot that is there is still found beside a round.
    let src = "part p material PLA {\n  a = box(40, 30, h: 20)\n  w = cut box(37, 26, h: 30) at {x: 0, y: 0, z: 3}\n  c = fillet a.top.edges 0.5\n}\ncheck min_wall(p) >= 1.6\n";
    let m = evaluate(src);
    assert_eq!(m.checks[0].pass, Some(false), "{}", m.checks[0].detail);
}

/// `rib[m]` with a worked out `m` names that copy, in a load as in a part.
#[test]
fn a_copy_is_named_by_a_worked_out_number() {
    let src = "param w = 100 in 80..120\nlet n = 2*floor(w/30) + 1\nlet m = (n + 1)/2\npart p material PLA {\n  b = box(w, 20, h: 5)\n  for i in 1..n { rib[i] = add box(3, 20, h: 5) on b.top at {x: (i - m)*14} }\n}\nfixed p.b.bottom\nload 5 N on p.rib[m].top toward -z\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(m.loads[0].loads[0].what.contains("rib4"), "{}", m.loads[0].loads[0].what);
}

/// Water dammed in two places is two pools, each with its way out, not one box round both.
#[test]
fn each_pool_says_where_it_runs_over() {
    let src = "part p material PLA {\n  a = box(60, 40, h: 10)\n  l = cut box(20, 30, h: 8) at {x: -15, y: 0, z: 6}\n  r = cut box(20, 30, h: 8) at {x: 15, y: 0, z: 4}\n  out = cut box(10, 8, h: 8) at {x: 28, y: 0, z: 7}\n}\ncheck water_held(p) <= 1 ml\n";
    let m = evaluate(src);
    let d = &m.checks[0].detail;
    assert!(d.contains("in 2 pools") && d.matches("until it runs over at").count() == 2, "{d}");
    // The left one stands to its rim; the right one runs out over the notch at z 7.
    assert!(d.contains("pools: 2.4 ml") && d.contains(", 10); 1.8 ml") && d.contains(", 7)"), "{d}");
}

/// A part that rests with a rounded edge is not "so tight that it rubs"; a plug in its hole is.
#[test]
fn only_a_wall_across_the_seat_rubs() {
    let seated = |src: &str| {
        let m = evaluate(src);
        assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
        m.checks[0].detail.clone()
    };
    let rests = seated("part a { b = box(40, 40, h: 10)\n  c = fillet b.top.edges 2 }\npart d { l = box(60, 60, h: 3) at {x: 0, y: 0, z: 10} }\ncheck seated(d, a)\n");
    assert!(!rests.contains("rubs"), "{rests}");
    let plug = seated("part a { b = box(20, 20, h: 10)\n  c = cut box(16, 16, h: 9) at {x: 0, y: 0, z: 4} }\npart d { l = box(24, 24, h: 2) at {x: 0, y: 0, z: 10}\n  s = add box(15.9, 15.9, h: 3) at {x: 0, y: 0, z: 7} }\ncheck seated(d, a)\n");
    assert!(plug.contains("rubs"), "{plug}");
}

/// A param nothing uses is a slider that does nothing.
#[test]
fn a_param_nothing_uses_is_told() {
    let idle = |src: &str| evaluate(src).diags.iter().filter(|d| d.code == "W0559").count();
    assert_eq!(idle("param liner = 2 in 0..4 // liner\npart p { b = box(20, 20, h: 5) }\n"), 1);
    assert_eq!(idle("param w = 20\nparam t = 5\npart p { b = box(w, 20, h: 5)\n  s = cut text(\"{t}\", size: 9, depth: 1) on b.top }\n"), 0);
}

/// A rubber cap with ribs that bite the tube is seated on it; a hard one runs into it.
#[test]
fn a_soft_cap_squeezed_on_is_seated() {
    let src = |soft: &str| format!("part leg material steel reference {{ b = box(25, 25, h: 40) at {{x: 0, y: 0, z: 4}} }}\npart cap material TPU {soft}{{\n  b = box(31, 31, h: 24)\n  s = cut box(24.6, 25.6, h: 24) at {{x: 0, y: 0, z: 4}}\n}}\ncheck seated(leg, cap)\n");
    let (soft, hard) = (evaluate(&src("soft ")), evaluate(&src("")));
    assert_eq!(soft.checks[0].pass, Some(true), "{}", soft.checks[0].detail);
    assert!(soft.checks[0].detail.contains("pressed 0.2 mm into"), "{}", soft.checks[0].detail);
    assert!(hard.checks[0].pass == Some(false) && hard.checks[0].detail.contains("soft"), "{}", hard.checks[0].detail);
}

/// The inside of a `0` cut in a face is an island of it: the face still has its name in a load.
#[test]
fn a_face_cut_in_pieces_by_a_label_keeps_its_name() {
    let src = "part p material PLA {\n  b = box(20, 20, h: 5)\n  arm = add box(60, 16, h: 5) at {x: 35, y: 0, z: 0}\n  label = cut text(\"10 ml\", size: 9, depth: 0.6, bold: true) on arm.top\n}\nfixed p.b.bottom\nload 5 N on p.arm.top toward -z\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
}

/// The size a label's warning asks for is clear, and is the smallest half millimetre that is.
#[test]
fn a_label_is_told_the_smallest_size_that_prints() {
    let warned = |size: f64| {
        let m = evaluate(&format!("part p material PLA {{\n  b = box(80, 30, h: 5)\n  t = cut text(\"15 ml\", size: {size}, depth: 0.6, bold: true) on b.top\n}}\n"));
        m.diags.iter().find(|d| d.code == "W0600").map(|d| d.fix.clone().unwrap_or_default())
    };
    let fix = warned(4.0).expect("too small to print");
    let size: f64 = fix.split("size: ").nth(1).and_then(|s| s.split(|c: char| !c.is_ascii_digit() && c != '.').next()).and_then(|s| s.trim_end_matches('.').parse().ok()).unwrap_or_else(|| panic!("no size in {fix}"));
    assert!(warned(size).is_none(), "{fix}");
    assert!(warned(size - 0.5).is_some(), "{fix}");
}

/// A cup whose round side is an arc about its own axis that stops short of it: a band of a ball,
/// turned the whole way round, cut, shelled and with a handle on it.
#[test]
fn a_band_of_a_ball_turns_all_the_way_round() {
    let cup = |r: f64, more: &str| {
        let t = 2f64.sqrt() - 1.0;
        let zc = 2.0 + (2f64.sqrt() - 0.3) * r;
        let turned = |r: f64, foot: f64, z: f64, rim: f64| format!("revolve(polygon([0, {z}], [{foot}, {z}], [{r}, {}, r: {r}], [{r}, {rim}], [0, {rim}]))", zc - t * r);
        ploceus_eval::evaluate(&format!("part cup material PETG {{\n  body = {}\n  cavity = cut {}\n{more}}}\n", turned(r + 2.0, 0.3 * r + 2.0 * t, 0.0, zc + 0.2 * r), turned(r, 0.3 * r, 2.0, zc + 0.2 * r)))
    };
    for r in [10.0, 12.3, 17.0, 30.0] {
        let m = cup(r, "");
        assert_eq!(m.errors(), 0, "{r}: {:?}", m.diags);
        let after: Vec<f64> = m.parts[0].features.iter().filter_map(|f| f.volume).collect();
        let held = after[0] - after[1];
        let exact = 0.898_11 * std::f64::consts::PI * r.powi(3);
        assert!((held / exact - 1.0).abs() < 1e-4, "{r}: {held} against {exact}");
    }
    let m = cup(17.0, "  hole = cut cylinder(d: 6, h: 60) at {x: 0, y: 0, z: 12} along +y\n  lip = fillet edges(body.top, body) 0.6\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    let m = ploceus_eval::evaluate("part cup material PETG {\n  body = revolve(polygon([0, 0], [6, 0], [19, 13, r: 19], [19, 26], [0, 26]))\n  hollow = shell body.top 2\n}\npart most material PETG {\n  body = revolve(polygon([0, 0], [6, 0], [19, 13, r: 19], [19, 26], [0, 26]), angle: 270) at {x: 60, y: 0, z: 0}\n}\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
}

/// A weight on a narrow strip of something soft is told as a pressure; on a wide face it is not.
#[test]
fn a_narrow_strip_of_rubber_is_told_what_presses_on_it() {
    let pad = |on: &str| {
        let src = format!("part pad material TPU {{\n  base = box(30, 30, h: 5)\n}}\nfixed pad.base.bottom\nload 12.5 kg on pad.base.top{on} toward -z\n");
        ploceus_eval::digest::digest(&ploceus_eval::evaluate(&src), &src, "pad.weave")
    };
    let narrow = pad(" within x 11..12.5");
    assert!(narrow.contains("pressing at 2.72 MPa where TPU"), "{narrow}");
    assert!(!pad("").contains("pressing at"), "{}", pad(""));
}

/// `volume(cup) <= 15` where 15 ml is meant: the check says what the bare number is.
#[test]
fn a_volume_against_a_bare_number_of_millilitres_is_told() {
    let said = |limit: &str| ploceus_eval::evaluate(&format!("part a material PETG {{\n  body = box(40, 40, h: 10)\n}}\ncheck volume(a) >= {limit}\n")).checks[0].detail.clone();
    assert!(said("15.8").contains("15.8 has no unit and is taken as 15.8 mm³"), "{}", said("15.8"));
    for fine in ["15000", "15 ml", "2"] {
        assert!(!said(fine).contains("no unit"), "{fine}: {}", said(fine));
    }
}

/// A flat end of a turned outline is `top`, and goes on having its number and the name it was
/// given; the two flats of a hexagon that face y have their numbers beside their names.
#[test]
fn a_side_keeps_its_name_and_number_where_it_has_another() {
    let turned = "part p material PETG {\n  body = revolve(polygon([0, 0], [20, 0], lip: [20, 30], [12, 30], [8, 10], [0, 10]))\n  pin = add cylinder(d: 3, h: 5) on body.side(lip) at {x: 16, y: 0}\n}\nfixed p.body.bottom\nload 10 N on p.body.side(lip) toward -z\n";
    let m = ploceus_eval::evaluate(turned);
    assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, turned, "t.weave"));
    let hex = format!("part p material PETG {{\n  body = cylinder(d: 30, h: 30)\n  socket = cut hex(af: 8, h: 20) at {{x: 0, y: 0, z: 0}}\n}}\nfixed {}\nload 10 N on p.body.top toward -z\n", (1..=6).map(|k| format!("p.socket.side({k})")).collect::<Vec<_>>().join(", "));
    let m = ploceus_eval::evaluate(&hex);
    assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, &hex, "t.weave"));
}

/// Two cones that fit are seated, though each is cut into facets of its own; one pushed in is not.
#[test]
fn a_cone_in_its_cone_is_seated() {
    for (down, seated) in [(0.0, true), (0.2, false)] {
        let src = format!("part cup material PETG {{\n  body = revolve(polygon([0, -8], [24, -8], [24, 14], [18, 14], [6, 2], [0, 2]))\n}}\npart plug reference {{\n  b = revolve(polygon([0, {0}], [14, {0}], [15, {1}], [15, 60], [0, 60]))\n}}\ncheck seated(plug, cup)\n", 10.0 - down, 11.0 - down);
        let m = ploceus_eval::evaluate(&src);
        assert_eq!(m.checks[0].pass, Some(seated), "{}", ploceus_eval::digest(&m, &src, "t.weave"));
    }
}

/// `round(x)` is the nearest whole number; a sharp corner inside a rounded one is told as that.
#[test]
fn round_and_a_sharp_corner_inside_a_rounded_one() {
    let src = "let n = round(110 / 14)\npart p material PETG {\n  body = rounded_box(60, 40, h: 20, r: 7)\n  room = cut box(54, 34, h: 20) at {x: 0, y: 0, z: 3}\n}\ncheck min_wall(p) >= 1.6\ncheck height(p) == n + 12\n";
    let m = ploceus_eval::evaluate(src);
    let said = ploceus_eval::digest(&m, src, "t.weave");
    assert_eq!(m.checks[1].pass, Some(true), "{said}");
    assert!(m.checks[0].pass == Some(false) && m.checks[0].detail.contains("sharp inside the rounded one of `body` (r 7)"), "{said}");
}

/// What is said of a part may stand on a line of its own inside it, as well as before its `{`.
#[test]
fn a_part_says_how_it_prints_inside_its_braces() {
    let inside = "part p material PETG {\n  print: flipped\n  infill: 40 walls: 4\n  body = box(30, 20, h: 10)\n  color: \"#e07b28\"\n}\n";
    let before = "part p material PETG print: flipped infill: 40 walls: 4 color \"#e07b28\" {\n  body = box(30, 20, h: 10)\n}\n";
    // (Past the first line, which has the time it took.)
    let said = |s: &str| ploceus_eval::digest(&ploceus_eval::evaluate(s), s, "t.weave").split_once('\n').expect("lines").1.to_string();
    assert_eq!(said(inside), said(before));
    let twice = before.replace("  body", "  print: -y\n  body");
    let m = ploceus_eval::evaluate(&twice);
    assert!(m.errors() == 1 && m.diags[0].message.contains("given twice"), "{:?}", m.diags);
}

/// A slanted flat side is offered for `side(-x)`, not the round end beside it; a face that is not
/// there is answered with where each of the others is; `print: bottom` is as modelled.
#[test]
fn a_face_not_there_is_answered_with_the_one_meant() {
    let src = "part p material PETG print: bottom {\n  body = box(40, 10, h: 10) at {x: 0, y: 5, z: 0}\n  lip = add stroke([10, 0], [15, -7], w: 3, h: 10, round: true) at {x: 0, y: 0, z: 0}\n  dish = add revolve(polygon([0, 0], [8, 0], [9, 12], [6, 13], [0, 12])) at {x: 0, y: 5, z: 10}\n}\nfixed p.body.bottom\nload 5 N on p.lip.side(-x) toward +x\nload 5 N on p.dish.lid toward -z\n";
    let m = ploceus_eval::evaluate(src);
    let fixes: Vec<&str> = m.diags.iter().filter(|d| d.code == "E0641").filter_map(|d| d.fix.as_deref()).collect();
    assert!(fixes.len() == 2 && fixes[0].contains("`p.lip.side(1)`"), "{fixes:?}");
    assert!(fixes[1].contains("side(3) (") && fixes[1].contains("z 22..23"), "{fixes:?}");
}

/// A tab that grows from an opening's wall fills none of it; one that goes across it does.
#[test]
fn an_opening_is_filled_by_what_lies_in_it() {
    let said = |tab: &str| {
        let src = format!("part p material PETG {{\n  body = box(40, 30, h: 10) at {{x: 0, y: 0, z: 0}}\n  mouth = cut box(20, 10, h: 10) at {{x: 0, y: 10, z: 0}}\n  tab = add {tab}\n}}\n");
        let m = ploceus_eval::evaluate(&src);
        m.parts[0].features[1].summary.contains("filled by")
    };
    assert!(!said("box(6, 24, h: 10) at {x: 13, y: 20, z: 0}"));
    assert!(said("box(20, 8, h: 10) at {x: 0, y: 11, z: 0}"));
}

/// A `for` goes through a list that is an item of another; a range may have steps; a point's
/// name is meant in `side(…)` also where a param is called the same; a cut loft ends in a `floor`.
#[test]
fn lists_in_lists_steps_and_names() {
    let src = "param seat = 92\nparam n = 3 in 2..5 step 1\nlet e = [[1, [5, 6]], [2, [7, 8]]]\nfor i, x in e {\n  part p[i] material PLA {\n    body = polygon([0, 0], [60, 0], seat: [60, 40], [0, 40], h: 20) at {x: i*200, y: 0, z: 0}\n    h = cut hole(d: 3, depth: 5) on body.side(seat) at {x: i*200 + 20, z: 10}\n    for j, q in x[2] {\n      peg[j] = add box(4, 4, h: q) at {x: i*200 + 10*j, y: 10, z: 20}\n    }\n    well = cut loft(rect(8, 8), rect(12, 12), at: [[i*200 + 45, 20, 5], [i*200 + 45, 20, 20.5]])\n    drain = cut hole(d: 3) on well.floor at {x: i*200 + 45, y: 20} through\n  }\n}\ncheck height(p[1]) >= 26\ncheck n >= 3\ncheck height(p[2]) >= 28\n";
    let m = ploceus_eval::evaluate(src);
    assert!(m.errors() == 0 && m.diags.is_empty(), "{:?}", m.diags);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
}

/// Two rounds that do not fit are told by where the points are; a round that takes the furthest
/// point off an outline says what is left; a cut that leaves a loose piece says which.
#[test]
fn rounds_that_do_not_fit_and_pieces_cut_off() {
    let src = "part a material PLA {\n  body = polygon([0, 0], [100, 0], [100, 20], [0, 60, 10], h: 10)\n}\npart b material PLA {\n  body = box(60, 40, h: 10) at {x: 0, y: 100, z: 0}\n  s = cut box(4, 50, h: 12) at {x: 20, y: 100, z: -1}\n}\npart c material PLA {\n  body = polygon([0, 200, 8], [10, 200, 8], [10, 230], [0, 230], h: 10)\n}\n";
    let m = ploceus_eval::evaluate(src);
    assert!(m.parts[0].features[0].summary.contains("reaches y 55.23 and not the 60"), "{}", m.parts[0].features[0].summary);
    assert!(m.diags.iter().any(|d| d.code == "E0341" && d.message.contains("from [0, 200] to [10, 200]")), "{:?}", m.diags);
    assert!(m.diags.iter().any(|d| d.code == "W0511" && d.fix.as_deref().is_some_and(|f| f.contains("8 x 40 x 10 mm at x 22..30"))), "{:?}", m.diags);
}

/// `arc(…)` in an outline: one exact round face, numbered as one point and named like one; the
/// other way round for a hollow; from axis to axis it is a ball.
#[test]
fn an_arc_by_its_centre_in_an_outline() {
    let src = "part c material PLA {\n  body = polygon([0, -6], seat: arc([20, 0], r: 6, from: -90, to: 90), [0, 6], h: 5)\n  hole = cut hole(d: 2, depth: 2) on body.round(seat) at {x: 26, y: 0, z: 2.5}\n}\npart ring material PLA {\n  body = polygon(arc([60, 0], r: 12, from: 30, to: 330), arc([60, 0], r: 9.5, from: 330, to: 30), h: 8)\n}\npart ball material PLA {\n  body = revolve(polygon(arc([0, 0], r: 10, from: -90, to: 90))) at {x: 100, y: 0, z: 10}\n}\n";
    let m = ploceus_eval::evaluate(src);
    assert!(m.errors() == 0, "{:?}", m.diags);
    let v = |i: usize| m.parts[i].mass_props().expect("built").volume;
    let pi = std::f64::consts::PI;
    assert!((v(1) - pi * (144.0 - 90.25) * 8.0 * 300.0 / 360.0).abs() < 1e-3, "{}", v(1));
    assert!((v(2) - 4.0 / 3.0 * pi * 1000.0).abs() < 1e-3, "{}", v(2));
    // Two ends, two arcs, top and bottom.
    assert_eq!(m.parts[1].body.as_ref().expect("built").faces.len(), 6);
}

/// The play of a chamfered foot in its well is the play at the side, not the wedge that the
/// chamfer opens beside where it stands; a flat step beside the seat still counts.
#[test]
fn clearance_leaves_out_the_chamfer_beside_the_seat() {
    let said = |foot: &str| {
        let src = format!("part cup material PLA {{\n  body = cylinder(d: 60, h: 20)\n  well = cut cylinder(d: 42, h: 17) at {{x: 0, y: 0, z: 3}}\n}}\npart puck material PLA {{\n  body = cylinder(d: 40, h: 10) at {{x: 0, y: 0, z: 3}}\n  {foot}\n}}\ncheck clearance(puck, cup) >= 0.9\n");
        let m = ploceus_eval::evaluate(&src);
        assert!(m.errors() == 0, "{:?}", m.diags);
        (m.checks[0].pass, m.checks[0].detail.clone())
    };
    for foot in ["foot = chamfer body.bottom.edges 1", "foot = fillet body.bottom.edges 2"] {
        assert_eq!(said(foot).0, Some(true), "{}", said(foot).1);
    }
    assert_eq!(said("step = cut tube(od: 41, id: 30, h: 0.4) at {x: 0, y: 0, z: 3}").0, Some(false));
}

/// A list of places that is empty for some sizes says so; a stack says in which order it lifts.
#[test]
fn empty_lists_and_stacks() {
    let m = ploceus_eval::evaluate("param n = 1 in 1..4\npart p material PLA {\n  body = box(40, 40, h: 5)\n  s = cut hole(d: 3) on body.top at [for i in 1..n if i > 1: {x: 5*i, y: 0}] through\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0504" && d.message.contains("empty") && d.fix.as_deref().is_some_and(|f| f.contains("for i in"))), "{:?}", m.diags);
    let m = ploceus_eval::evaluate("part base material PLA {\n  b = box(60, 60, h: 5)\n}\nfor i in 1..3 {\n  part disc[i] material PLA {\n    b = cylinder(d: 50, h: 5) at {x: 0, y: 0, z: 5*i}\n  }\n}\nassembly {\n  for i in 1..3: disc[i] slide +z range [0, 60]\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "W0570" && d.fix.as_deref().is_some_and(|f| f.contains("`check sequence(\"disc3=60\", \"disc2=60\", \"disc1=60\")`"))), "{:?}", m.diags);
}

/// `repeat … around body` takes the one axis its round faces have, and so does `.side` of a turned
/// profile, whose sides have numbers; a box has none. The wall of a hollow goes by both its names.
#[test]
fn around_a_turned_body_and_the_wall_of_a_hollow() {
    let src = |around: &str| format!("part rook material PLA {{\n  body = revolve([0, 0], [15, 0], [15, 5], [9, 9], [9, 30], [0, 30]) at {{x: 50, y: 0, z: 0}}\n  gaps = cut box(4, 4, h: 3) at {{x: 58, y: 0, z: 27}} repeat 4 around {around}\n}}\n");
    for around in ["body", "body.side", "body.side(2)"] {
        let m = ploceus_eval::evaluate(&src(around));
        assert!(m.errors() == 0, "{around}: {:?}", m.diags);
        let c = m.parts[0].mass_props().expect("built").centroid;
        assert!((c.x - 50.0).abs() < 1e-6 && c.y.abs() < 1e-6, "{around}: {c:?}");
    }
    let m = ploceus_eval::evaluate("part p material PLA {\n  body = box(20, 20, h: 5)\n  dots = cut box(2, 2, h: 3) on body.top at {x: 5, y: 0} repeat 4 around body\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0541"), "{:?}", m.diags);
    let m = ploceus_eval::evaluate("part cup material PLA {\n  body = box(40, 40, h: 20)\n  well = cut cylinder(d: 30, h: 17) on body.top\n  line = cut box(4, 1, h: 0.5) on well.bore at {angle: 90, z: 8}\n}\n");
    assert!(m.errors() == 0, "{:?}", m.diags);
}

/// What overlaps has no gap; a cut through two walls says where each is; an end of an outline that
/// lies on its side is not the underside; a scrap left by a cut is not held up with a post; the
/// name of a param in an included file says which line brings it.
#[test]
fn overlaps_scraps_and_sideways_ends() {
    let m = ploceus_eval::evaluate("part a material PLA {\n  b = box(20, 20, h: 5)\n}\npart c material PLA {\n  b = box(20, 20, h: 5) at {x: 15, y: 0, z: 0}\n}\npart d material PLA {\n  b = box(20, 20, h: 5) at {x: 35, y: 0, z: 0}\n}\ncheck gap(a, c) >= 0\ncheck gap(c, d) >= 0\n");
    assert_eq!((m.checks[0].pass, m.checks[1].pass), (Some(false), Some(true)), "{:?}", m.checks);
    let m = ploceus_eval::evaluate("part w material PLA {\n  b = box(40, 40, h: 20)\n  s = cut box(36, 20, h: 17) on b.top\n  scoop = cut box(10, 34, h: 10) at {x: 0, y: -3, z: 12}\n}\npart o material PLA {\n  b = polygon([0, 0], [20, 0], [0, 20], h: 40) at {x: 60, y: 0, z: 0} along +x\n}\nfixed o.b.bottom\nload 5 N on o.b.top toward -z\n");
    let d = ploceus_eval::digest::digest(&m, "", "w.weave");
    assert!(d.contains("in 2 separate places: y -20..-10 and 10..14"), "{d}");
    assert!(d.contains("the flat end facing -x, not the underside"), "{d}");
    let m = ploceus_eval::evaluate("printer { material: PLA }\npart cup print: -z {\n  body = box(40, 40, h: 20)\n  low = cut cylinder(d: 22, h: 5) at {x: 0, y: 0, z: 0}\n  slit = cut tube(od: 30, id: 20, h: 22) at {x: 0, y: 0, z: 0}\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "W0511") && !m.diags.iter().any(|d| d.code == "W0750"), "{:?}", m.diags);
}

/// Sheet with its edges rounded is as thick as it was; a line engraved in it is no slot through it;
/// and the pattern says what stops it.
#[test]
fn rounded_and_engraved_sheet() {
    let of = |more: &str| ploceus_eval::evaluate(&format!("part tag material ss304 made: cut {{\n  body = box(80, 40, h: 3)\n  line = cut stroke([-20, 5], [20, 5], w: 0.8, h: 5) at {{x: 0, y: 0, z: {more}\n}}\n"));
    let codes = |m: &ploceus_eval::Model| m.diags.iter().map(|d| format!("{} {}", d.code, d.message)).collect::<Vec<_>>();
    let through = of("-1}\n  soft = fillet body.top.edges 0.5");
    assert!(codes(&through).iter().any(|c| c.starts_with("W0769") && c.contains("slot 0.8 mm wide in 3 mm sheet")), "{:?}", codes(&through));
    let marked = of("2.7}");
    assert!(!codes(&marked).iter().any(|c| c.starts_with("W0769")), "{:?}", codes(&marked));
}

/// A handle swept along straight runs and bends, its ends flush with a round body's rim; and a
/// round in a bay, beside a bay that already has one.
#[test]
fn flush_handles_and_rounds_in_bays() {
    for (r, h) in [(3, 7), (3, 4), (2, 10)] {
        let m = evaluate(&format!("part cup material PETG {{\n  body = cylinder(d: 52.8, h: 70)\n  handle = add sweep(rect(15, 8, r: {r}), along: path([25, 0, {h}], [52, 0, {h}], [52, 0, 36], [25, 0, 63], r: 9))\n}}\n"));
        assert!(m.errors() == 0, "{r} {h}: {:?}", m.diags);
    }
    let bay = |first: &str| format!("let R = (37*37 + 23*23)/46\nlet half = asin(37/R)\npart tray material PLA print: bottom {{\n  base = box(173, 80, h: 25.4)\n{first}  b2 = cut polygon(arc([0, R], r: R, from: -90 - half, to: -90 + half), [37, 28], [-37, 28], h: 54) at {{x: -27, y: 0, z: 2.4}} along +x\n  f2 = fillet edges(b2.round(1), [b2.floor, b2.opening]) 9\n}}\n");
    let alone = evaluate(&bay(""));
    let first = "  b1 = cut polygon(arc([0, R], r: R, from: -90 - half, to: -90 + half), [37, 28], [-37, 28], h: 54) at {x: -83, y: 0, z: 2.4} along +x\n  f1 = fillet edges(b1.round(1), [b1.floor, b1.opening]) 9\n";
    let beside = evaluate(&bay(first));
    assert!(alone.errors() == 0 && beside.errors() == 0, "{:?} {:?}", alone.diags, beside.diags);
    // What each round adds: the same in every bay.
    let of = |m: &Model, n: &str| {
        let f = &m.parts[0].features;
        let k = f.iter().position(|f| f.name == n).expect("there");
        f[k].volume.expect("built") - f[k - 1].volume.expect("built")
    };
    assert!(of(&alone, "f2") > 1.0, "{}", of(&alone, "f2"));
    assert!((of(&alone, "f2") - of(&beside, "f2")).abs() < 0.5 && (of(&beside, "f1") - of(&beside, "f2")).abs() < 0.5, "{} {} {}", of(&alone, "f2"), of(&beside, "f1"), of(&beside, "f2"));
}

/// The upright edges of a box that stands on a slab with rounded edges, wherever its wall comes
/// down in the round; and what a selection leaves out because an earlier round took it.
#[test]
fn uprights_on_a_rounded_slab() {
    for w in [36, 40, 44] {
        let m = evaluate(&format!("part a material PLA {{\n  slab = box(100, 46, h: 20)\n  soft = fillet slab.top.edges 5\n  top = add box(50, {w}, h: 40) at {{x: 0, y: 0, z: 10}}\n  up = fillet edges(top.side(+x), top.side(+y)) 3\n}}\n"));
        assert!(m.errors() == 0, "{w}: {:?}", m.diags);
    }
    let m = evaluate("part p material PLA {\n  wall = box(60, 4, h: 40)\n  lips = fillet wall.top.edges, wall.bottom.edges 1.2\n  base = add box(100, 60, h: 5) at {x: 0, y: 0, z: -4}\n  roots = fillet edges(base.top, wall) 2\n}\n");
    assert!(m.diags.iter().all(|d| d.code != "W0533" || d.message.contains("`lips` took the edges")), "{:?}", m.diags);
}

/// What an `intersect` shape leaves faces out of the part, under the names of an added shape.
#[test]
fn faces_an_intersect_leaves() {
    let m = clean("part a material PLA {\n  body = box(60, 60, h: 30)\n  flats = intersect box(40, 40, h: 20) at {x: 0, y: 0, z: 5}\n  pin = add cylinder(d: 8, h: 10) on flats.side(+x)\n  low = add cylinder(d: 8, h: 10) on flats.bottom\n  up = add cylinder(d: 8, h: 10) on flats.top at {x: 10, y: 10}\n}\n");
    close(volume(&m, "a"), 32000.0 + 3.0 * PI * 16.0 * 10.0);
    // (By the names they had, too.)
    let old = clean("part a material PLA {\n  body = box(60, 60, h: 30)\n  flats = intersect box(40, 40, h: 20) at {x: 0, y: 0, z: 5}\n  low = add cylinder(d: 8, h: 10) on flats.floor\n  up = add cylinder(d: 8, h: 10) on flats.opening\n}\ncheck top(a) >= 34.9\ncheck bottom(a) <= -4.9\n");
    assert!(old.checks.iter().all(|c| c.pass == Some(true)), "{:?}", old.checks);
}

/// The curved side of a sheet stands straight, however its triangles lean; a part that lacks a
/// feature neither passes nor fails; a dry thing is not told of the water it would keep; and what
/// is asked in the wrong words is answered with the right ones.
#[test]
fn said_only_where_it_is_so() {
    let m = evaluate("part fish material ss304 made: cut {\n  body = polygon([-6, -12], spline([-4.6, -3], [4, 8.8], [23, 15.4], [46, 5.8]), [62, 1], [62, -7], spline([46, -11.6], [22, -21.8], [2, -21]), h: 3)\n  fin = add polygon([18, 12], [27, 20.5, r: 4], [39.5, 20.5, r: 1.5], [37, 8], h: 3) at {x: 0, y: 0, z: 0}\n  joints = fillet edges(body, fin, along: z) 2\n}\n");
    assert!(m.errors() == 0 && !m.diags.iter().any(|d| d.code == "W0768"), "{:?}", m.diags);
    let m = evaluate("part s material PLA {\n  body = box(10, 10, h: 80) at {x: 20, y: 0, z: 5}\n  foot = add box(60, 40, h: 5) on nowhere.top\n  arm = add box(60, 10, h: 5) at {x: 40, y: 0, z: 80}\n}\ncheck tip_angle(s) >= 15\n");
    assert!(m.errors() > 0 && m.checks[0].pass.is_none(), "{:?}", m.checks);
    let cup = |name: &str| format!("part {name} material PLA {{\n  body = box(40, 40, h: 20)\n  well = cut box(36, 36, h: 17) on body.top\n}}\n");
    let told = |src: &str| ploceus_eval::digest(&evaluate(src), src, "t.weave").contains("ml of water (");
    assert!(!told(&cup("tray")) && told(&cup("soap_dish")));
    let m = evaluate("part a material PLA {\n  body = cylinder(d: 23, h: 5)\n  ring = add revolve(circle(d: 1.9) at [11.5, 0])\n  e = fillet edges(body.top.edges, body) 0.5\n}\n");
    let d = rendered(&m, "");
    assert!(d.contains("the outline of that face alone"), "{d}");
}

/// A cut loft has a floor also while both its ends are shut in; a number in a list item says how
/// often a line is repeated; a run or an arc of an outline has a name; the end of an arc may be
/// written once more.
#[test]
fn floors_counts_and_names_of_runs() {
    let m = clean("part a material PLA {\n  body = box(90, 60, h: 40)\n  c = cut loft(rect(20, 20, r: 4), rect(26, 26, r: 4), at: [0, 20]) at {x: -20, y: 0, z: 10}, {x: 20, y: 0, z: 10}\n  r = fillet c.floor.edges 2\n  mouth = cut box(26, 26, h: 15) at {x: -20, y: 0, z: 29}, {x: 20, y: 0, z: 29}\n}\n");
    assert_eq!(m.parts.len(), 1);
    let m = clean("let rows = [[-20, 3], [0, 2], [20, 1]]\npart a material PLA {\n  body = box(90, 60, h: 5)\n  for i, g in rows, k in 1..3 if k <= g[2] {\n    pin[10*i + k] = add box(2, 2, h: 5) on body.top at {x: g[1], y: k*8}\n  }\n  for i, g in rows {\n    for k in 1..g[2] { low[10*i + k] = add box(2, 2, h: 5) on body.top at {x: g[1], y: -k*8} }\n  }\n  for k in 1..rows[1][2] { end[k] = add box(2, 2, h: 5) on body.top at {x: 40, y: k*8} }\n}\n");
    close(volume(&m, "a"), 27000.0 + 15.0 * 20.0);
    clean("part a material PLA {\n  body = polygon([0, 0], [40, 0], back: [44, 10], hump: spline([36, 26], [20, 30], [8, 24]), [0, 14], h: 6)\n  p = add cylinder(d: 2, h: 3) on body.side(hump)\n  q = add cylinder(d: 2, h: 3) on body.side(back)\n}\n");
    let m = clean("part b material PLA {\n  body = polygon([0, 10], [0, -10], nose: arc([20, 0], r: 10, from: -90, to: 90), [20, 10], h: 5)\n  c = chamfer body.round(nose).edges 0.5\n}\npart d material PLA {\n  body = polygon([0, 10], [0, -10], arc([20, 0], r: 10, from: -90, to: 90), h: 5) at {x: 0, y: 50, z: 0}\n}\n");
    close(volume(&m, "d"), 5.0 * (400.0 + 50.0 * PI));
    assert!(volume(&m, "b") < volume(&m, "d"));
}

/// Refusals and warnings that say where and why: a path that turns back, a bridge at its widest,
/// a corner that starts in the air just outside a wall, a screw's hole against a wall.
#[test]
fn says_where_and_why() {
    let text = |src: &str| rendered(&evaluate(src), src);
    let d = text("part a material PLA {\n  h = sweep(circle(d: 6), along: path([0, 0, 0], [30, 0, 36], [28, 0, 28], [0, 0, 60], r: 9))\n}\n");
    assert!(d.contains("turns back on itself: at point 2 ([30, 0, 36])"), "{d}");
    let d = text("printer { material: TPU }\npart a print: -z {\n  body = box(60, 60, h: 20)\n  under = cut box(10, 50, h: 10) at {x: 0, y: 0, z: 0}\n}\n");
    assert!(d.contains("the material spans (widest near ("), "{d}");
    let d = text("part wall material PLA {\n  b = box(60, 5, h: 60) at {x: 0, y: 2.5, z: 0}\n}\npart plate material PLA {\n  b = box(40, 4, h: 40) at {x: 0, y: -2, z: 10}\n  s = cut hole(M4 clearance) on b.side(-y) at {x: 0, z: 30} through\n  vent = cut hole(d: 12) on b.side(-y) at {x: 0, z: 18} through\n}\n");
    assert!(d.contains("plate.vent") && !d.contains("`plate.s` comes out flat"), "{d}");
}

/// A round on a rib that meets a wall at a few degrees; a bevel over the joint of two faces that
/// leans a hair from square to its edge; two cuts level with each other, drawn on different planes,
/// through one free-form side.
#[test]
fn aslant_walls_near_square_joints_and_level_cuts() {
    clean("part a material PLA {\n  wall = box(40, 10, h: 120) at {x: 0, y: -5, z: 0}\n  fin = add polygon([-1, 0], [20, 0], tip: [20, 6], [-1, 110], h: 6) at {x: -3, y: 0, z: 0} along +x\n  soft = fillet edges(fin.side(tip), [fin.top, fin.bottom]) 1\n}\n");
    clean("let r_lip = 66.5 + 22/55*14 + 0.5\nlet z_cone = 96 - (r_lip - 48)\nlet top = z_cone - 6\npart b material PLA {\n  body = revolve(polygon([85, 2], [102, 2], [102, 7], [r_lip + 5, 94, r: 40], [r_lip + 5, 114, r: 2], [r_lip, 114, r: 2], [66.5, 100], [48, 100], [48, 96], [r_lip, z_cone, r: 8], [94, 12, r: 3], [85, 7]))\n  arch = cut polygon([-38, -1], [38, -1], [38, top - 38, r: 24], [0, top, r: 4], [-38, top - 38, r: 24], h: 300) at {x: 0, y: -150, z: 0} along +y\n  soft = chamfer edges(body, arch) 1\n}\n");
    clean("part c material PLA {\n  scoop = loft(polygon([0, -33, r: 16], [95, -33, r: 27], [95, 33, r: 27], [0, 33, r: 16]), polygon([-5, -41, r: 20], [103, -41, r: 34], [103, 41, r: 34], [-5, 41, r: 20]), h: 38)\n  rim = cut polygon([67, 3], [125, 3], [125, 43], [67, 43], h: 140) at {x: 0, y: -70, z: 0} along +y\n  hollow = cut polygon([3, -30], [115, -30], [115, 30], [3, 30], h: 38) at {x: 0, y: 0, z: 3}\n}\n");
}

/// How often a line is repeated may be worked out with `PI` and `cos`; one name for several made in
/// a loop; a line that closes on itself; a printed thread; the feet a thing stands on.
#[test]
fn counts_loops_threads_and_feet() {
    let m = clean("let R = 40\nlet pitch = 2*PI*R/round(2*PI*R/12) * cos(30)\nlet rows = floor((90 - 4) / pitch)\npart a material PLA {\n  body = box(120, 20, h: 10)\n  for i in 1..rows { hole[i] = cut cylinder(d: 3, h: 30) at {x: 10*i - 45, y: 0, z: -5} }\n}\n");
    assert_eq!(m.parts[0].features.len(), 1 + 8);
    let text = |src: &str| rendered(&evaluate(src), src);
    let d = text("part a material PLA {\n  body = box(60, 20, h: 5)\n  for i in 1..2 { fin[i] = add box(5, 5, h: 9) on body.top at {x: 20*i - 30, y: 0} }\n  soft = fillet fin.top.edges 1\n}\n");
    assert!(d.contains("`fin` was made in a loop") && d.contains("`fin[1]` to `fin[2]`"), "{d}");
    let d = text("part a material PLA {\n  loop = stroke([0, 0], [40, 0], [40, 30], [0, 30], [0, 0], w: 5, h: 10)\n}\n");
    assert!(d.contains("one line cannot close on itself"), "{d}");
    let d = text("part a material PETG print: bottom {\n  body = cylinder(d: 60, h: 14)\n  stud = add thread(d: 22, pitch: 3, l: 16, real: true) on body.top\n}\n");
    assert!(!d.contains("W0751"), "{d}");
    let stand = "part stand material PETG {\n  body = cylinder(d: 80, h: 60) at {x: 0, y: 0, z: 3}\n}\n";
    let tip = |src: String| evaluate(&src).checks[0].detail.clone();
    let bare = tip(format!("{stand}check tip_angle(stand) >= 5\n"));
    let feet = tip(format!("{stand}part pad bought {{\n  disc = cylinder(d: 10, h: 3) at {{x: 25, y: 0, z: 0}}, {{x: -25, y: 0, z: 0}}, {{x: 0, y: 25, z: 0}}, {{x: 0, y: -25, z: 0}}\n}}\ncheck tip_angle(stand) >= 5\n"));
    assert!(bare.contains("starts to tip it") && !bare.contains("standing on"), "{bare}");
    let deg = |s: &str| s.split(" is ").nth(1).and_then(|s| s.split(' ').next()).and_then(|n| n.parse::<f64>().ok()).unwrap();
    assert!(feet.contains("standing on `pad`") && deg(&feet) < deg(&bare) - 10.0, "{feet} | {bare}");
}

/// The end of a lofted grip lying on a flat rounds all the way down to it, as a cylinder's does.
#[test]
fn a_round_that_runs_into_a_flat_from_both_sides() {
    let taken = |shape: &str| {
        let part = |r: &str| volume(&clean(&format!("part a material PLA {{\n  handle = {shape} at {{x: 0, y: 0, z: 8}} along +x\n  belly = cut box(200, 60, h: 20) at {{x: 0, y: 0, z: -20}}\n{r}}}\n")), "a");
        part("") - part("  butt = fillet edges(handle.top, handle.side) 7\n")
    };
    let (loft, plain) = (taken("loft(ellipse(26, 26), ellipse(25, 24.9), h: 60)"), taken("cylinder(d: 25, h: 60)"));
    assert!((loft - plain).abs() < 0.05 * plain, "{loft} {plain}");
}

/// Written once more where it is clear what is meant: the point a run starts from or ends at; the
/// edges of several faces.
#[test]
fn ends_of_runs_and_edges_of_a_list() {
    let once = clean("part a material PLA {\n  body = polygon([0, 0], [40, 0], [40, 20], spline([30, 26], [20, 22], [10, 28]), [0, 20], h: 6)\n}\n");
    let twice = clean("part a material PLA {\n  body = polygon([0, 0], [40, 0], [40, 20], spline([40, 20], [30, 26], [20, 22], [10, 28], [0, 20]), [0, 20], h: 6)\n}\n");
    close(volume(&twice, "a"), volume(&once, "a"));
    let last = clean("part a material PLA {\n  body = polygon([0, 20], [0, 0], [40, 0], [40, 20], spline([40, 20], [30, 26], [20, 22], [10, 28], [0, 20]), h: 6)\n}\n");
    close(volume(&last, "a"), volume(&once, "a"));
    clean("part a material PLA {\n  a = box(20, 20, h: 5)\n  b = add box(10, 10, h: 5) on a.top\n  soft = chamfer [a.top, b.top].edges 0.5\n}\n");
}

/// Which way a thing tips; one size for all of a scale's numbers; a unit after a name; the flat
/// face of a panel that leans; many lines of one kind told once.
#[test]
fn which_way_which_size_which_face() {
    let text = |src: &str| rendered(&evaluate(src), src);
    let m = evaluate("part stand material PLA {\n  body = box(80, 30, h: 60)\n}\npart ring material PLA {\n  body = cylinder(d: 40, h: 60) at {x: 200, y: 0, z: 0}\n}\ncheck tip_angle(stand) >= 5\ncheck tip_angle(ring) >= 5\n");
    let d = |i: usize| m.checks[i].detail.clone();
    assert!(d(0).contains("starts to tip it toward ") && (d(0).contains("tip it toward -y") || d(0).contains("tip it toward +y")), "{}", d(0));
    assert!(!d(1).contains("tip it toward"), "{}", d(1));
    let d = text("part a material PLA {\n  body = box(60, 20, h: 5)\n  n = add text(\"3\", size: 5, h: 0.6) on body.top\n}\n");
    assert!(d.contains("which does for every digit"), "{d}");
    let d = text("param lean = 5\npart a material PLA {\n  body = box(60, 20, h: 5) draft lean deg\n}\n");
    assert!(d.contains("a unit goes with a number only"), "{d}");
}

/// What is seen of a side by the name the outline gives it or by the way it looks; a corner of a
/// block in a rounded corner, measured to the exact faces; how much of a room is filled.
#[test]
fn sides_seen_corners_measured_rooms_filled() {
    let m = clean("part a material PLA {\n  b = polygon([-20, 0], [20, 0], [20, 30], face: [-20, 40], h: 10)\n}\ncheck visible(a.b.side(face)) >= 99\ncheck visible(a.b.side(-x)) >= 99\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    let m = evaluate("part lid material PLA {\n  body = rounded_box(116, 81, h: 40, r: 9)\n  hollow = cut rounded_box(112, 77, h: 38, r: 7) at {x: 0, y: 0, z: 0}\n}\npart block reference {\n  b = box(100, 65, h: 30)\n}\ncheck gap(lid, block) >= 3\n");
    let gap = 7.0 - 2f64.sqrt();
    assert!(m.checks[0].detail.contains(&format!("is {:.3} mm", gap)), "{}", m.checks[0].detail);
    let m = clean("part a material PLA {\n  b = box(60, 40, h: 10)\n  room = cut pocket(inset: 2, depth: 5) on b.top\n  hill = add box(28, 36, h: 5) on room.floor\n}\n");
    assert!(m.parts[0].features[1].summary.contains("50% filled by `hill`"), "{}", m.parts[0].features[1].summary);
}

/// Shapes that run into each other level: how far each goes, and all of what a line names is held.
#[test]
fn stakes_level_with_their_frame() {
    let m = evaluate("part t material PLA print: -y {\n  bar = box(100, 5, h: 6) at {x: 0, y: 0, z: 40}\n  stakes = add box(6, 5, h: 41) at [{x: -47, y: 0, z: 0}, {x: 0, y: 0, z: 0}, {x: 47, y: 0, z: 0}]\n}\nfixed t.stakes.side(+y) within z 0..30\nload 5 N on t.bar.top toward -z\n");
    let stakes = m.parts[0].features[1].extent.unwrap();
    assert!(stakes.0.z.abs() < 1e-9 && stakes.1.z > 40.0, "{stakes:?}");
    let area: f64 = m.loads[0].supports.iter().map(|s| s.faces.area).sum();
    close(area, 3.0 * 6.0 * 30.0);
}

/// A slide at a slant is a way off; four discs in one bought part are four to buy; what a later cut
/// takes of a shape added before it.
#[test]
fn slants_pieces_and_what_is_cut_away() {
    let m = evaluate("part body material PLA print: -z {\n  b = box(60, 80, h: 80)\n  seat = cut stroke([0, 40], [60, 100], w: 20.6, h: 40, round: true) at {x: -20, y: 0, z: 0} along +x\n}\npart hub material PLA print: -x {\n  d = cylinder(d: 20, h: 39.4) at {x: -19.7, y: 0, z: 40} along +x\n}\nassembly {\n  hub slide [0, 1, 1] range [0, 70]\n}\n");
    assert!(!m.diags.iter().any(|d| d.code == "W0577"), "{}", m.diags.iter().map(|d| d.message.clone()).collect::<String>());
    let m = evaluate("part tray material PLA {\n  b = box(80, 80, h: 5) at {x: 0, y: 0, z: 2}\n}\npart pads bought \"Rubber pad 10 mm\" {\n  d = cylinder(d: 10, h: 2) at grid(2, 2, 60, 60)\n}\npart kit bought \"Pack of 2 feet\" {\n  d = cylinder(d: 8, h: 2) at {x: 0, y: 10, z: 0}, {x: 0, y: -10, z: 0}\n}\n");
    let bom = m.notes.iter().find(|n| n.code == "N0202").map(|n| n.text.clone()).unwrap_or_default();
    assert!(bom.contains("4x Rubber pad") && !bom.contains("2x Pack"), "{bom}");
    let m = clean("part a material PLA {\n  b = box(60, 40, h: 10)\n  ramp = add polygon([0, 0], [40, 0], [40, 20], h: 30) at {x: -20, y: 15, z: 10} along -y\n  post = add box(4, 4, h: 5) on b.top at {x: -28, y: 0}\n  door = cut box(30, 20, h: 30) at {x: 10, y: 0, z: 10}\n}\n");
    assert!(m.parts[0].features[1].summary.contains("cut away by `door`"), "{}", m.parts[0].features[1].summary);
}

/// A lock nut in the hexagon cut for it has room; a hole in a flange with rounded edges is as far
/// from its edge as the wall is, not as where the round starts.
#[test]
fn nuts_in_their_hexagons_and_walls_under_rounds() {
    let nut = |pocket: &str| format!("part a material PLA {{\n  b = box(30, 30, h: 10)\n  hole1 = cut hole(M4 clearance) on b.bottom through\n}}\npart c material PLA {{\n  b = box(30, 30, h: 12) at {{x: 0, y: 0, z: 10}}\n  bore = cut cylinder(d: 4.5, h: 40) at {{x: 0, y: 0, z: 0}}\n  seat = cut {pocket} at {{x: 0, y: 0, z: 15}}\n}}\nhardware M4x25 socket head x1 at a.hole1 nut: lock\n");
    let w = |s: &str| evaluate(s).diags.iter().filter(|d| d.code == "W0584").count();
    assert_eq!(w(&nut("hex(af: 7.3, h: 20)")), 0);
    assert_eq!(w(&nut("hex(af: 6.5, h: 20)")), 1);
    let ear = |y: f64| format!("part a material PLA {{\n  b = polygon([0, 0], [40, 0], [40, 10, r: 3], [0, 10, r: 3], h: 20) at {{x: 0, y: 0, z: 0}} along +y\n  hole1 = cut hole(M5 clearance) at {{x: {y}, y: 10, z: 10}} along -z through\n}}\n");
    let w = |s: &str| evaluate(s).diags.iter().filter(|d| d.code == "W0527").count();
    assert_eq!(w(&ear(33.5)), 0);
    assert_eq!(w(&ear(36.6)), 1);
}

/// `+-` is no number's sign, and a face that became one with a neighbour's says whose edges a
/// chamfer on it takes.
#[test]
fn plus_minus_and_faces_that_became_one() {
    let m = evaluate("part a material PLA {\n  b = box(40, 30, h: 20)\n}\ncheck height(a) == 20 +- 0.1\n");
    assert!(m.diags.iter().any(|d| d.code == "E0101" && d.fix.as_deref().is_some_and(|f| f.contains("199.9..200.1"))));
    clean("let far(u, v) = 20 + u + v\npart a material PLA {\n  b = polygon([0, 0], [far(-2, 3), 0], [far(-2, -1), far(3, -2)], h: 20)\n}\n");
    let m = evaluate("part a material PLA {\n  b = box(40, 30, h: 20)\n  arm = add box(10, 30, h: 10) at {x: 0, y: 25, z: 0}\n  foot = chamfer arm.bottom.edges 1\n}\n");
    assert!(m.parts[0].features[2].summary.contains("is one face with `b`'s there"), "{}", m.parts[0].features[2].summary);
}

/// Copies of a wrapped cut that run on into each other: the joint is no edge, so the rim is
/// rounded over it, and end walls that meet leave nothing between them, though the wave's width
/// was worked out with pi to eight places.
#[test]
fn rims_of_repeated_waves_are_rounded() {
    let m = clean("param waves = 6\nlet od = 48.4\nlet q = 3.14159265*od/waves/4\nlet t = 0.55\nlet r = 0.8*q*sqrt(1 + t*t)/t\npart ring material PLA print: bottom {\n  body = cylinder(d: od, h: 34)\n  edge = cut polygon([-2*q, 0], [-q, t*q, r: r], [q, -t*q, r: r], [2*q, 0], [2*q + 1.5, 12], [-2*q - 1.5, 12], depth: 5.2) on body.side at {angle: 0, z: 28.75} wrap repeat waves around z\n  bore = cut cylinder(d: 42, h: 35) at {x: 0, y: 0, z: -0.5}\n  soft = fillet edges(edge, [body, bore]) 1\n}\ncheck single_solid(ring)\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)));
    let m = clean("param waves = 6\nlet od = 48.4\nlet q = 3.14159265*od/waves/4\nlet t = 0.55\nlet r = 0.8*q*sqrt(1 + t*t)/t\npart ring material PLA print: bottom {\n  body = cylinder(d: od, h: 34)\n  edge = cut polygon([-2*q, 0], [-q, t*q, r: r], [q, -t*q, r: r], [2*q, 0], [2*q, 12], [-2*q, 12], depth: 5.2) on body.side at {angle: 0, z: 28.75} wrap repeat waves around z\n  bore = cut cylinder(d: 42, h: 35) at {x: 0, y: 0, z: -0.5}\n}\ncheck single_solid(ring)\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)));
}

/// A size below nought in a printer's bed or a pick, and a cut's wall on the wrong side: each says
/// what to write.
#[test]
fn beds_picks_and_walls_opposite() {
    let fix = |s: &str, code: &str| evaluate(s).diags.iter().find(|d| d.code == code).and_then(|d| d.fix.clone()).unwrap_or_default();
    let block = |l: &str| format!("part a material PLA {{\n  b = box(40, 30, h: 10)\n{l}}}\n");
    assert!(fix(&format!("printer {{ bed: 256, 256, 256 }}\n{}", block("")), "E0101").contains("bed: size("));
    assert!(fix(&block("  r = fillet b.edges(along: y) and top 1\n"), "E0106").contains("not joined with `and`"));
    let f = fix(&block("  c = cut box(42, 20, h: 6) at {x: 0, y: -8, z: 6}\n  d = cut hole(d: 3) on c.side(-y) at {x: 0, z: 0} through\n"), "E0515");
    assert!(f.contains("`c.side(+y)`"), "{f}");
}

/// A lid on its thread does not slide off: its joint is a screw, and nothing bends. Two parts in
/// each other name the features that meet. A look left to judge is no warning. Copies whose ends
/// meet at an angle are told apart from a corner of the outline.
#[test]
fn screwed_lids_overlaps_and_looks() {
    let jar = |joint: &str| format!("part cup material PETG print: bottom {{\n  body = cylinder(d: 40, h: 30)\n  neck = add thread(d: 30, pitch: 2, l: 10, real: true) on body.top\n  hollow = cut cylinder(d: 20, depth: 36) at {{x: 0, y: 0, z: 40}} along -z\n}}\npart lid material PETG print: top {{\n  cap = cylinder(d: 40, h: 14) at {{x: 0, y: 0, z: 30.2}}\n  socket = cut thread(d: 30.6, pitch: 2, depth: 10.4, real: true, mates: cup.neck) on cap.bottom\n}}\nassembly {{\n  {joint}\n}}\n");
    let said = |m: &ploceus_eval::Model| m.notes.iter().filter(|n| n.code == "N0300").map(|n| n.text.clone()).collect::<Vec<_>>();
    let slid = said(&evaluate(&jar("lid slide +z range [0, 30]")));
    assert!(slid.len() == 1 && slid[0].contains("lid screw +z at {x: 0, y: 0, z: 0} lead 2 range"), "{slid:?}");
    let turned = said(&evaluate(&jar("lid screw +z at {x: 0, y: 0, z: 0} lead 2 range [0, 1800]")));
    assert!(!turned.iter().any(|n| n.contains("write its joint")), "{turned:?}");
    let m = evaluate("part a material PLA {\n  plate = box(40, 30, h: 5)\n  post = add box(6, 6, h: 20) on plate.top\n}\npart b material PLA {\n  arm = box(20, 20, h: 5) at {x: 12, y: 0, z: 15}\n}\ncheck looks(\"a plain post on a plate\")\n");
    let d = m.diags.iter().find(|d| d.code == "W0520").expect("they overlap");
    assert!(d.message.contains("where `a.post` and `b.arm` meet"), "{}", d.message);
    assert_eq!(m.diags.len(), 1, "{:?}", m.diags.iter().map(|d| d.code).collect::<Vec<_>>());
}

/// A straight loft between two smooth outlines of other proportions has no crease between its
/// sides: it is hollowed, its rim rounded and its foot bevelled like any other.
#[test]
fn lofts_of_rounded_outlines_have_no_crease() {
    let hull = |rest: &str| format!("let line(back, front, half) = polygon(\n  [-back, -0.76*half, r: 6], [-12, -1.04*half, r: 72], [28.8, -0.86*half, r: 33.6], [front, 0, r: 6],\n  [28.8, 0.86*half, r: 33.6], [-12, 1.04*half, r: 72], [-back, 0.76*half, r: 6])\npart boat material PETG print: bottom {{\n  hull = loft(line(54, 46, 21), line(60, 63, 29), h: 34)\n{rest}}}\n");
    let whole = volume(&clean(&hull("")), "boat");
    let m = clean(&hull("  keel = chamfer hull.bottom.edges 1\n  inside = shell hull.top 2.4\n  rim = fillet hull.top.edges 0.8\n"));
    let left = volume(&m, "boat");
    assert!(left > 0.15 * whole && left < 0.35 * whole, "{left} of {whole}");
    clean("let o(l, w, r) = polygon([-l, -w, r: r], [l, -0.6*w, r: r], [l, 0.6*w, r: r], [-l, w, r: r])\npart a material PLA {\n  b = loft(o(30, 20, 8), o(45, 24, 10), h: 30)\n  s = shell b.top 2\n}\n");
}

/// What a fix says suits the place: a blind round hole closes in a cone and not with a rib in
/// its middle, a part standing on what pokes out of its flat face is told what does, a named
/// side says where it runs.
#[test]
fn fixes_that_suit_the_place() {
    let fix = |m: &Model, code: &str| m.diags.iter().find(|d| d.code == code).and_then(|d| d.fix.clone()).unwrap_or_else(|| panic!("no {code}: {:?}", m.diags.iter().map(|d| d.code).collect::<Vec<_>>()));
    let m = evaluate("part post material PETG print: bottom {\n  body = cylinder(d: 30, h: 60)\n  socket = cut cylinder(d: 18, depth: 20) on body.bottom\n}\n");
    let f = fix(&m, "W0752");
    assert!(f.contains("socket_roof = cut cone(17.8, 1.6") && !f.contains("rib"), "{f}");
    let m = evaluate("part rack material PETG print: +y {\n  plate = box(200, 6, h: 100) at {x: 0, y: -3, z: 0}\n  shelf = add stroke([-2, 50], [-50, 50], w: 5, h: 180, round: true) at {x: -90, y: 0, z: 0} along +x\n}\n");
    let f = fix(&m, "W0751");
    assert!(f.starts_with("`shelf` sticks out 0.5 mm past `plate."), "{f}");
    let src = "part p material PLA {\n  b = polygon([0, 0], [40, 0], free: [40, 10], [10, 40], [0, 40], h: 5)\n}\n";
    let r = ploceus_eval::digest(&evaluate(src), src, "t.weave");
    assert!(r.contains("(side `free` (40, 10) to (10, 40))"), "{r}");
}

/// Turned shapes whose side bows less than a circle about the axis would: a barrel, a gently
/// tapered post. Each is hollowed and rounded like any other.
#[test]
fn barrels_and_rings() {
    let barrel = |rest: &str| format!("part p material PLA {{\n  b = revolve(polygon([0, 0], [20, 0], [26, 30, r: 90], [20, 60], [0, 60]))\n{rest}}}\n");
    // The profile's corner is an arc of 90 mm, tangent to both sides.
    let whole = volume(&clean(&barrel("")), "p");
    let cones = 2.0 * PI * 30.0 / 3.0 * (20.0 * 20.0 + 20.0 * 26.0 + 26.0 * 26.0);
    assert!(whole < cones && whole > 0.93 * cones, "{whole} of {cones}");
    let left = volume(&clean(&barrel("  s = shell b.top 3\n  r = fillet b.top.edges 1\n  f = chamfer b.bottom.edges 1\n")), "p");
    assert!(left > 0.15 * whole && left < 0.4 * whole, "{left} of {whole}");
    let ring = |rest: &str| volume(&clean(&format!("part r material PLA {{\n  b = revolve(circle(d: 10) at [30, 0]{rest})\n}}\n")), "r");
    close(ring(""), 2.0 * PI * 30.0 * PI * 25.0);
    close(ring(", angle: 180"), PI * 30.0 * PI * 25.0);
}

/// A bent bar that goes on from a post with the post's own circle, sunk into it or flush.
#[test]
fn a_bent_bar_goes_on_from_a_post() {
    for from in [30, 20] {
        let v = volume(&clean(&format!("part a material PLA {{\n  b = cylinder(d: 20, h: 30)\n  c = add sweep(circle(d: 20), along: path([0, 0, {from}], [0, 0, 50], [30, 0, 50], r: 15))\n}}\n")), "a");
        let want = PI * 100.0 * (35.0 + 15.0 * PI / 2.0 + 15.0);
        assert!((v - want).abs() < 1e-4 * want, "from {from}: {v} != {want}");
    }
}

/// The end of a hook rounded all round, where a flange stands on the plate by an edge shorter
/// than the round is wide: the round stops at the plate.
#[test]
fn a_round_beside_a_short_edge_on_a_wall() {
    let hook = |r: f64| format!("part h material PLA {{\n  plate = polygon([-90, -14], [90, -14], [90, 129], [-90, 129], h: 8) at {{x: 0, y: 0, z: 0}} along -y\n  saddle = add revolve(polygon([70, 0], [81, 0], [81, 1], [75, 7], [75, 40], [70, 40])) at {{x: 0, y: -8, z: 0}} along -y\n  below = cut box(x: 200, y: 60, z: 100) at {{x: 0, y: -38, z: -100}}\n{}}}\n", if r > 0.0 { format!("  soft = fillet edges(below.opening, saddle) {r}\n") } else { String::new() });
    let sharp = volume(&clean(&hook(0.0)), "h");
    // (Each end's outline is 34 + 33 + 5 + 8.5 + 1 mm long: a round takes (1 - pi/4) r² of each.)
    for r in [0.8, 1.2, 2.0] {
        let took = sharp - volume(&clean(&hook(r)), "h");
        let about = 2.0 * 87.0 * (1.0 - PI / 4.0) * r * r;
        assert!(took > 0.75 * about && took < 1.1 * about, "r {r}: took {took}, about {about}");
    }
}

/// What is said suits the design: what hangs on a wall has its screws in the wall, many features
/// after one failure take one line, and a hole to push something out by is no crushed cable.
#[test]
fn what_is_said_of_holes_walls_and_skipped_lines() {
    let src = "mounted on wall\npart p material PLA {\n  b = box(60, 6, h: 40)\n  s = cut hole(M4 countersunk) on b.side(-y) at [{x: -20, z: 20}, {x: 20, z: 20}] through\n}\n";
    let r = ploceus_eval::digest(&evaluate(src), src, "t.weave");
    assert!(!r.contains("go into nothing in the design"), "{r}");
    let stand = |word: &str| format!("// {word}\npart s material PLA {{\n  b = cylinder(d: 60, h: 30)\n  seat = cut cylinder(d: 40, depth: 20) on b.top\n  out = cut cylinder(d: 20, depth: 10) on b.bottom\n}}\npart egg reference {{\n  e = cylinder(d: 39, h: 40) at {{x: 0, y: 0, z: 10}}\n}}\n");
    let crushed = |m: &Model| m.diags.iter().any(|d| d.code == "W0543");
    assert!(!crushed(&evaluate(&stand("push it out from below"))));
    let src = "part p material PLA {\n  b = box(20, 20, h: 10)\n  bad = add box(5, 5, h: 5) on b.nowhere\n  c1 = cut hole(d: 2) on bad.top through\n  c2 = cut hole(d: 2) on bad.top through\n  c3 = cut hole(d: 2) on bad.top through\n  c4 = cut hole(d: 2) on bad.top through\n}\n";
    let r = ploceus_eval::digest(&evaluate(src), src, "t.weave");
    assert!(r.contains("each uses what failed: c1, c2, c3, c4\n"), "{r}");
}

#[test]
fn a_shell_whose_walls_meet_smoothly() {
    // The hood runs out level with the pot: where the two and their blend lie flat to each other
    // the wall inside is found whatever the size.
    let src = |size: f64| {
        format!(
            "param size = {size}\nlet s = size / 108\nlet out = 44 * s\npart pig material PETG {{\n  pot = revolve(polygon([0, 0], [43*s, 0], spline([51*s, 14*s], [54*s, 38*s], [52.5*s, 68*s], [43*s, 97*s], [27*s, 117*s]), [9*s, 128*s], [0, 128*s]))\n  hood = add loft(ellipse(92*s, 102*s), ellipse(84*s, 66*s), at: [[0, -2*s, 0], [0, 0, out]]) at {{x: 0, y: -60*s + out*cos(20), z: 82*s - out*sin(20)}} along [0, -cos(20), sin(20)]\n  blend = fillet edges(hood.side, pot) 5\n  inside = shell hood.top 3\n}}\n"
        )
    };
    for size in [97.0, 115.0] {
        let m = evaluate(&src(size));
        assert!(m.errors() == 0, "{size}: {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    }
}

#[test]
fn one_end_of_a_stroke_is_rounded() {
    let wide = |round: &str| {
        let m = evaluate(&format!("part p material PLA {{\n  b = stroke([0, 0], [20, 0], w: 6, h: 3{round})\n}}\n"));
        assert!(m.errors() == 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let (lo, hi) = m.parts[0].body.as_ref().unwrap().bounds().unwrap();
        ((lo.x * 100.0).round() / 100.0, (hi.x * 100.0).round() / 100.0)
    };
    assert_eq!(wide(""), (0.0, 20.0));
    assert_eq!(wide(", round: true"), (-3.0, 23.0));
    assert_eq!(wide(", round: end"), (0.0, 23.0));
    assert_eq!(wide(", round: start"), (-3.0, 20.0));
    let m = evaluate("part p material PLA {\n  b = stroke([0, 0], [20, 0], w: 6, h: 3, round: middle)\n}\n");
    assert!(m.errors() > 0);
}

#[test]
fn guesses_overlaps_and_edges_are_told_plainly() {
    // Two that overlap have no clearance of 0 or more.
    let two = |x: f64| format!("part a {{\n  b = box(10, 10, h: 10)\n}}\npart c {{\n  b = box(10, 10, h: 10) at {{x: {x}, y: 0, z: 0}}\n}}\ncheck clearance(a, c) >= 0\n");
    assert_eq!(evaluate(&two(9.0)).checks[0].pass, Some(false));
    assert_eq!(evaluate(&two(12.0)).checks[0].pass, Some(true));
    // What tips by a weight nobody gave is a guess, and one that was given is not.
    let stand = |weighs: &str| format!("part s material PLA print: bottom {{\n  b = box(60, 60, h: 6)\n}}\npart roll reference{weighs} {{\n  r = cylinder(d: 50, h: 80) at {{x: 0, y: 0, z: 6}}\n}}\ncheck tip_angle(s, with: roll) >= 10 deg\n");
    let guessed = |m: &Model| m.diags.iter().any(|d| d.code == "W0732");
    assert!(guessed(&evaluate(&stand(""))));
    assert!(!guessed(&evaluate(&stand(" weighs 120 g"))));
    // An outline pushed up is not "turned from a profile".
    let m = evaluate("part p {\n  a = polygon([0, 0], [20, 0], [20, 10, r: 3], [0, 10], h: 5)\n  f = fillet edges(a.side, a.top) 1\n}\n");
    assert!(!m.diags.iter().any(|d| d.fix.as_deref().is_some_and(|f| f.contains("turned from a profile"))), "{:?}", m.diags);
    // A gap closed by a later line is not told of.
    let gap = |last: &str| format!("part p {{\n  a = box(20, 20, h: 5)\n  b = add box(5, 20, h: 5) at {{x: 14, y: 0, z: 0}}\n{last}}}\n");
    let open = |m: &Model| m.diags.iter().any(|d| d.code == "W0526" || d.code == "W0511");
    assert!(open(&evaluate(&gap(""))));
    assert!(!open(&evaluate(&gap("  c = add box(10, 20, h: 5) at {x: 12, y: 0, z: 0}\n"))));
}

#[test]
fn two_steps_that_look_the_same_way_are_said() {
    let hook = |line: &str| evaluate(&format!("part h material PETG {{\n  b = polygon([0, 0], [30, 0], [30, 20], [24, 20], [24, 6], [6, 6], [6, 40], [0, 40], h: 10)\n}}\nfixed h.b.side(8)\nload 5 N on {line} toward -y\n"));
    let said = |m: &Model| m.diags.iter().filter(|d| d.code == "W0639").count();
    let (both, one) = (hook("h.b.side(+y)"), hook("h.b.side(3)"));
    assert_eq!((both.errors(), said(&both)), (0, 1), "{:?}", both.diags);
    assert_eq!((one.errors(), said(&one)), (0, 0), "{:?}", one.diags);
}

#[test]
fn small_arches_print_and_wide_ones_do_not() {
    // A hoop's peak, rounded on the edges of its opening too.
    let hoop = |w: f64| format!("part p material PLA print: bottom {{\n  b = box(60, 8, h: 50)\n  o = cut polygon([-20, -1], [20, -1], [20, 10], [{a}, {z}, r: {r}], [-{a}, {z}, r: {r}], [-20, 10], h: 20) at {{x: 0, y: 10, z: 0}} along -y\n  f = fillet edges(o, b) 1\n}}\n", a = w / 2.0, z = 30.0 - w / 2.0, r = w / 4.0);
    let held = |m: &Model| m.diags.iter().any(|d| d.code == "W0751");
    let (small, wide) = (evaluate(&hoop(3.0)), evaluate(&hoop(24.0)));
    assert!(!held(&small), "{:?}", small.diags);
    // A wide one is told of, as a level hole too big to bridge or as an overhang.
    assert!(wide.diags.iter().any(|d| d.code == "W0751" || d.code == "W0753"), "{:?}", wide.diags);
}

/// Arcs that touch each other: each name is its own arc's, in whatever order they are written.
#[test]
fn touching_arcs_keep_their_own_names() {
    let arcs = ["outer: arc([0, 0], r: 20, from: 0, to: 180)", "left: arc([-17, 0], r: 3, from: 180, to: 360)", "inner: arc([0, 0], r: 14, from: 180, to: 0)", "right: arc([17, 0], r: 3, from: 180, to: 360)"];
    for first in 0..4 {
        let order: Vec<&str> = (0..4).map(|k| arcs[(first + k) % 4]).collect();
        for (name, r) in [("outer", 20.0), ("left", 3.0), ("inner", 14.0), ("right", 3.0)] {
            let m = evaluate(&format!("part p material PETG {{\n  b = polygon({}, h: 10)\n}}\nfixed p.b.round({name})\n", order.join(", ")));
            assert_eq!(m.errors(), 0, "{name}, first {first}: {:?}", m.diags);
            close(m.loads[0].supports[0].faces.area, r * PI * 10.0);
        }
    }
}

/// A round end that touches both walls of a ring: it builds, and its mirror image is as large.
#[test]
fn a_round_end_that_just_touches_both_walls_builds() {
    for x in [7.0, 9.5, 11.0, 11.05, 11.3, 11.5] {
        let m = clean(&format!("let ly = sqrt(12.8*12.8 - {x}*{x})\nlet a = atan2(ly, {x})\npart p material PETG {{\n  ring = polygon(arc([0, 0], r: 14.1, from: -a, to: 180 + a), arc([0, 0], r: 11.5, from: 180 + a, to: -a), h: 20)\n  r = add stroke([{x}, -ly], [{x} + 4.5, -ly - 5], w: 2.6, h: 20, round: true)\n  l = add stroke([-{x}, -ly], [-{x} - 4.5, -ly - 5], w: 2.6, h: 20, round: true)\n}}\n"));
        let of = |n: &str| m.parts[0].features.iter().find(|f| f.name == n).unwrap().volume.unwrap();
        let (right, left) = (of("r") - of("ring"), of("l") - of("r"));
        assert!(right > 300.0 && (right - left).abs() < 1e-3, "{x}: {right} {left}");
    }
}

/// An outline with smooth sides grows and shrinks by the same all round, or says what is in the way.
#[test]
fn an_outline_with_smooth_sides_grows() {
    let dish = |g: f64| format!("let pot = polygon([-26, -38], [26, -38], spline([44, -24], [50, -2], [42, 20]), [27, 32], spline([16, 41], [0, 44], [-16, 41]), [-27, 32], spline([-42, 20], [-50, -2], [-44, -24]))\npart p material PLA {{\n  a = pot(h: 12)\n  b = cut pot(grow: -{g}, h: 20) at {{x: 0, y: 0, z: 8}}\n}}\ncheck min_wall(p) >= {g} - 0.001\ncheck min_wall(p) <= {g} + 0.001\n");
    for g in [2.0, 3.0, 5.0] {
        let m = clean(&dish(g));
        assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{g}: {:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    }
    let waist = "let w = polygon([-20, 0], spline([-3, 15]), [-20, 30], [20, 30], spline([3, 15]), [20, 0])\npart p material PLA {\n  a = w(grow: -4, h: 5)\n}\n";
    let m = evaluate(waist);
    assert!(m.diags.iter().any(|d| d.code == "E0321" && d.message.contains("run into each other")), "{:?}", m.diags);
}

#[test]
fn fixes_that_work_are_the_ones_offered() {
    // A round that stops short: what is offered runs all the way.
    let arm = |line: &str| format!("part p material PETG {{\n  body = polygon([0, -9.5, r: 4], [90, -13, r: 60], [150, -13, r: 11], [150, 13, r: 11], [90, 13, r: 60], [0, 9.5, r: 4], h: 20)\n  top = intersect polygon([-1, 0], [-1, 6], [50, 6, r: 20], [68, 15, r: 20], [151, 15], [151, 0], h: 60) at {{x: 0, y: -30, z: 0}} along +y\n  soft = {line}\n}}\n");
    let stops = |m: &Model| m.diags.iter().find(|d| d.code == "W0533").map(|d| d.fix.clone().unwrap());
    let fix = stops(&evaluate(&arm("fillet edges(body.side(1), top) 2"))).expect("it stops short");
    assert!(!fix.contains("<those>"), "{fix}");
    let line = fix.split('`').nth(1).unwrap();
    let m = evaluate(&arm(&format!("{line} 2")));
    assert!(m.errors() == 0 && stops(&m).is_none(), "{line}: {:?}", m.diags);
    // Letters too near each other: what is offered prints.
    let sign = |with: &str| evaluate(&format!("part p material PLA made: printed {{\n  b = box(160, 40, h: 3)\n  t = add text(\"salt & rosemary\", {with}, h: 0.6) on b.top\n}}\n"));
    let thin = |m: &Model| m.diags.iter().find(|d| d.code == "W0600").map(|d| d.fix.clone().unwrap());
    let with = thin(&sign("size: 6")).expect("thin");
    let with = with.split('`').nth(1).unwrap();
    assert!(with.contains("spacing") && thin(&sign(with)).is_none(), "{with}");
    // All of those made in a loop, in one check.
    let cards = |w: &str| evaluate(&format!("part base material PLA {{\n  b = box(60, 60, h: 6)\n}}\nfor i in 1..3 {{\n  part card[i] material PLA {{ c = box(20, 2, h: 30) at {{x: 0, y: 15*(i - 2), z: 6}} }}\n}}\ncheck tip_angle(base, with: {w}) >= 20\n"));
    let (all, listed) = (cards("card"), cards("[for i in 1..3: card[i]]"));
    assert_eq!(listed.checks[0].pass, Some(true), "{:?} {}", listed.diags, listed.checks[0].detail);
    let angle = |m: &Model| m.checks[0].detail.split(" is ").nth(1).unwrap().split(" deg").next().unwrap().to_string();
    assert_eq!(angle(&all), angle(&listed));
}

/// Two circles in one plane that touch: one point, not two a hair apart with a sliver between them.
#[test]
fn a_round_end_as_wide_as_what_it_meets_leaves_no_sliver() {
    for (r, w) in [(14.1, 2.6), (12.4, 3.0), (20.05, 2.4), (9.7, 1.8)] {
        for deg in [200, 222, 237] {
            let m = clean(&format!("part p material PETG {{\n  ring = tube(od: 2*{r}, id: 2*({r} - {w}), h: 12)\n  lip = add stroke([({r} - {w}/2)*cos({deg}), ({r} - {w}/2)*sin({deg})], [({r} + 9)*cos({deg}), ({r} + 9)*sin({deg}) - 3], w: {w}, h: 12, round: true)\n}}\n"));
            assert!(!m.diags.iter().any(|d| d.code == "W0598"), "{r} {w} {deg}: {:?}", m.diags);
        }
    }
}

/// `stroke` with arcs among its points: one width all along, its hollow side by the arc's name.
#[test]
fn a_line_with_arcs_in_it_keeps_its_width() {
    let ring = clean("part p material PETG {\n  c = stroke(arc([0, 0], r: 10, from: 20, to: 340), w: 3, h: 6)\n}\n");
    close(ring.parts[0].features[0].volume.unwrap(), 320f64.to_radians() * 10.0 * 3.0 * 6.0);
    for (from, to, x) in [("-a", "180 + a", 16.0), ("180 + a", "-a", -16.0)] {
        for a in [15.0, 40.0, 60.0] {
            let m = clean(&format!("let a = {a}\npart p material PETG {{\n  c = stroke([{x}, -22], bore: arc([0, 0], r: 12.8, from: {from}, to: {to}), [-({x}), -22], w: 2.6, h: 20, round: true)\n}}\nfixed p.c.round(bore)\ncheck min_wall(p) >= 2.58\n"));
            assert_eq!(m.checks[0].pass, Some(true), "{from} {a}: {}", m.checks[0].detail);
            // (The bore, and not the outside: its radius is 11.5.)
            let area = m.loads[0].supports[0].faces.area;
            assert!(area < (200.0f64 + 2.0 * a).to_radians() * 11.5 * 20.0 && area > 160f64.to_radians() * 11.5 * 20.0, "{from} {a}: {area}");
        }
    }
    // Bends beside an arc, and what cannot be drawn.
    let hook = clean("part p material PETG {\n  h = stroke([60, 0], [60, 40, r: 5], [80, 40], arc([80, 30], r: 10, from: 90, to: -90), [70, 20], w: 4, h: 6)\n}\n");
    close(hook.parts[0].features[0].volume.unwrap(), (35.0 + 2.5 * PI + 15.0 + 10.0 * PI + 10.0) * 4.0 * 6.0);
    for bad in ["stroke(arc([0, 0], r: 1, from: 0, to: 200), w: 3, h: 6)", "stroke(arc([0, 0], r: 10, from: 5, to: 355), w: 3, h: 6, round: true)"] {
        let m = evaluate(&format!("part p material PETG {{\n  c = {bad}\n}}\n"));
        assert!(m.diags.iter().any(|d| d.code == "E0341" && d.fix.is_some()), "{bad}: {:?}", m.diags);
    }
}

/// A lopsided outline's own inside, on the face the outline made: the wall is the same all round.
#[test]
fn an_outlines_own_inside_lines_up_with_it() {
    let pot = "let pot = polygon([0, 0, r: 6], [80, 0, r: 20], [60, 50, r: 12], [10, 40, r: 8])\n";
    for (at, spin) in [("", ""), (" at {x: 100, y: 5, z: 3}", ""), (" at {x: 30, y: -20, z: 0}", " spin 90")] {
        let m = clean(&format!("{pot}part p material PLA {{\n  body = pot(h: 12){at}{spin}\n  well = cut pot(grow: -2, depth: 10) on body.top{spin}\n}}\ncheck min_wall(p) >= 1.99\ncheck min_wall(p) <= 2.01\n"));
        assert!(m.checks.iter().all(|c| c.pass == Some(true)) || !spin.is_empty(), "{at}{spin}: {:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
    }
    // A shape of another size is counted from the middle of the face, as ever.
    let small = "let tri = polygon([0, 0], [20, 0], [0, 10])\npart p material PLA {\n  body = box(60, 40, h: 5) at {x: 50, y: 0, z: 0}\n  t = cut tri(grow: -1, depth: 2) on body.top\n}\n";
    let m = evaluate(small);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
}

#[test]
fn the_reason_told_is_the_one_there_is() {
    // Slopes high up in a part that stands on a flat ring: no flat to cut at its foot.
    let cup = evaluate("part p material PLA print: bottom {\n  b = tube(od: 60, id: 57, h: 60)\n  o = cut cylinder(d: 34, h: 80) at {x: 0, y: 40, z: 30} along -y\n}\n");
    assert!(cup.diags.iter().all(|d| !d.fix.as_deref().unwrap_or("").contains("lies on a round")), "{:?}", cup.diags);
    // A name put on the point where its side ends.
    let m = evaluate("part p material PLA {\n  b = polygon([0, 0], [40, 0], outer: [40, 20, r: 5], [0, 20], h: 5)\n  c = chamfer b.round(outer).edges 0.5\n  d = add box(4, 2, h: 2) on b.side(rim)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0514"), "{:?}", m.diags);
}

/// How much a feature took off the part's first one's volume.
fn took(m: &ploceus_eval::Model, name: &str) -> f64 {
    let fs = &m.parts[0].features;
    let k = fs.iter().position(|f| f.name == name).unwrap();
    fs[k - 1].volume.unwrap() - fs[k].volume.unwrap()
}

/// A hole in a face that is not picked is no reason to refuse a round along the face's outline, and
/// what it leaves of the face still goes by every name it had.
#[test]
fn a_round_past_a_hole_that_is_not_picked() {
    let leaf = |hole: &str, r: f64, more: &str| {
        let m = clean(&format!("part leaf material PETG {{\n  blade = polygon([-2.6, -2], spline([-8.3, -12.4], [-11.5, -22], [-7.1, -36]), [-1.2, -46], [1.2, -46], spline([7.1, -36], [11.5, -22], [8.3, -12.4]), [2.6, -2], h: 4)\n  eye = add cylinder(d: 10.4, h: 4) at {{x: 0, y: 0, z: 0}}\n  {hole}\n  soft = fillet edges(blade.top, [blade, eye]) {r}\n  {more}\n}}\n"));
        took(&m, "soft")
    };
    for r in [0.6, 1.2, 1.5] {
        let hole = "hole = cut hole(d: 4.4) on eye.top at {x: 0, y: 0} through";
        close(leaf(hole, r, "rim = chamfer edges(eye.top, hole) 0.5"), leaf("", r, ""));
    }
}

/// Many holes' rims at once: the same material goes as from them one by one.
#[test]
fn rims_all_round_go_together() {
    let m = clean("part p material PETG {\n  b = tube(od: 60, id: 54, h: 30)\n  h = cut hex(af: 6, depth: 4) on b.outside at [for i in 1..12: {angle: 30*i, z: 15}]\n  soft = chamfer edges(b.outside, h) 0.4\n}\n");
    let one = clean("part p material PETG {\n  b = tube(od: 60, id: 54, h: 30)\n  h = cut hex(af: 6, depth: 4) on b.outside at [for i in 1..1: {angle: 30*i, z: 15}]\n  soft = chamfer edges(b.outside, h) 0.4\n}\n");
    close(took(&m, "soft"), 12.0 * took(&one, "soft"));
}

/// The play of one feature of a part: how far that feature is, though others of the part touch.
#[test]
fn the_play_of_one_feature_among_others_that_touch() {
    let m = clean("part cup reference { b = cylinder(d: 40, h: 60) }\npart sleeve material PETG {\n  b = tube(od: 50, id: 44, h: 30)\n  pads = add tube(od: 45, id: 40, h: 5) at {x: 0, y: 0, z: 10}\n}\ncheck clearance(sleeve.b, cup) >= 1.9\ncheck clearance(sleeve.b, cup) <= 2.1\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
}

/// Two faces that meet in a thin edge: the reason is told, as no size mends it.
#[test]
fn a_thin_edge_is_told_as_one() {
    let m = evaluate("part p material PETG {\n  b = polygon([0, 0], [40, 0], [40, 10], h: 10)\n}\ncheck min_wall(p) >= 6\n");
    assert!(m.checks[0].pass == Some(false) && m.checks[0].detail.contains("sharp edge of about 14°"), "{}", m.checks[0].detail);
}

/// A round end as wide as an oval bar, on either end of it and at the foot of a bent one: half an
/// ellipsoid more, and no slivers where the two are tangent.
#[test]
fn a_round_end_as_wide_as_an_oval_bar() {
    for (w, d) in [(16.0, 30.0), (18.0, 32.0), (20.0, 9.0)] {
        let half = std::f64::consts::PI / 12.0 * w * d * w;
        for (bar, z) in [(format!("ellipse({w}, {d}, h: 40)"), 0), (format!("ellipse({w}, {d}, h: 40)"), 40), (format!("sweep(ellipse({w}, {d}), along: path([0, 0, 0], [0, 0, 60], [60, 0, 60], r: 20))"), 0)] {
            let m = clean(&format!("part p material PETG {{\n  bar = {bar}\n  tip = add ellipsoid({w}, {d}, h: {w}) at {{x: 0, y: 0, z: {z}}}\n}}\n"));
            assert!(m.diags.iter().all(|d| d.code != "W0598"), "{bar}: {:?}", m.diags);
            let more = -took(&m, "tip");
            assert!((more - half).abs() < 1e-3 * half, "{bar}: {more} for {half}");
        }
    }
}

/// How sharply a bar may turn goes by how far it reaches towards the inside of the turn.
#[test]
fn a_flat_bar_swept_round_a_corner() {
    clean("part p material PETG { bar = sweep(ellipse(8, 40), along: path([0, 0, 0], [0, 0, 60], [60, 0, 60], r: 8)) }\n");
    let m = evaluate("part p material PETG { bar = sweep(ellipse(40, 8), along: path([0, 0, 0], [0, 0, 60], [60, 0, 60], r: 8)) }\n");
    assert!(m.diags.iter().any(|d| d.code == "E0520" && d.message.contains("towards the inside of that bend")), "{:?}", m.diags);
}

/// A stretch between two arcs about one centre, at any size.
#[test]
fn two_arcs_about_one_centre() {
    for tall in [75, 83, 90, 97, 101, 110] {
        clean(&format!("let k = {tall}/90\npart p material PLA {{\n  b = revolve(polygon(arc([0, 18*k], r: 20*k + 0.3, from: asin(-0.4), to: 50), arc([0, 18*k], r: 22.3*k, from: 50, to: asin(-0.4))), start: 20, angle: 12)\n}}\n"));
    }
}

/// Outlines whose sides go on into an arc all but smoothly: bevelled and rounded like others.
#[test]
fn corners_that_are_all_but_smooth() {
    for k in [0.41, 0.4139, 0.4141, 0.41421, 0.414214, 0.41422, 0.415] {
        for dress in ["chamfer", "fillet"] {
            clean(&format!("let r = 49.6\npart p material PLA {{\n  b = polygon([-{k}*r, -r], [{k}*r, -r], arc([0, 0], r: r, from: -45, to: 0), [r, r*0.9, r: 1.2], [-r, r*0.9, r: 1.2], arc([0, 0], r: r, from: 180, to: 225), h: 8.4)\n  e = {dress} b.top.edges 0.8\n}}\n"));
        }
    }
}

/// A bent handle that starts inside a round one of its own size, on a part that is only there to
/// be measured against.
#[test]
fn a_hook_on_a_reference_handle_of_its_size() {
    for a in [90, 210] {
        clean(&format!("let ux = 62*cos({a})\nlet uy = 62*sin({a})\npart u reference {{\n  body = revolve(polygon([0, 0], [5, 0], [5, 60], [14, 75], [26, 420], [22, 600], [8, 640], [8, 780], [0, 780])) at {{x: ux, y: uy, z: 8.2}}\n  hook = add sweep(circle(d: 16), along: path([ux, uy, 778.2], [ux, uy, 888.2], [ux + 80*cos({a}), uy + 80*sin({a}), 888.2], [ux + 80*cos({a}), uy + 80*sin({a}), 828.2], r: 38))\n}}\n"));
    }
}

/// Sizes offered for a round on both edges of a wall are ones the wall has room for.
#[test]
fn a_round_offered_fits_the_wall() {
    let m = evaluate("part p material PETG {\n  b = box(40, 26, 20)\n  s = shell b.top 0.6\n  q = fillet b.top 0.6\n}\n");
    let fix = m.diags.iter().find(|d| d.code == "E0520").and_then(|d| d.fix.clone()).unwrap_or_default();
    assert!(!fix.contains("0.45"), "{fix}");
}

const WHALE: &str = "let hull = polygon([-50, 0], spline([-47, 14], [-36, 22], [-20, 24], [-2, 19], [14, 11], [27, 9]), [32, 11], [35, 3], spline([25, -9], [8, -20], [-14, -25], [-35, -22], [-47, -13]))\n";

/// The inside of an outline with no middle of its own, cut into what the outline made: it stands
/// right round it by itself, whatever the curve does when moved.
#[test]
fn the_inside_of_a_curved_outline_lines_up() {
    let of = |at: &str| took(&clean(&format!("{WHALE}part p material PLA {{\n  body = hull(h: 22)\n  basin = cut hull(grow: -2.4, depth: 19) on body.top{at}\n}}\n")), "basin");
    close(of(""), of(" at {x: 0, y: 0}"));
}

/// The foot of the walls round a floor whose outline turns sharp corners between curved sides, one
/// side all but used up: rounded and bevelled, with and without something standing on the floor.
#[test]
fn a_floor_with_sharp_corners_between_curved_sides() {
    let of = |on: &str, dress: &str| -took(&clean(&format!("{WHALE}part p material PLA {{\n  body = hull(h: 22)\n  basin = cut hull(grow: -2.4, depth: 19) on body.top\n{on}  s = {dress} edges(basin.floor, basin) 3\n}}\n")), "s");
    let on = "  eye = add cylinder(d: 7, h: 5) on basin.floor at {x: -31, y: 5}\n  low = add cylinder(d: 7, h: 1.2) on basin.floor at {x: -10, y: 5}\n";
    let (round, bevel) = (of("", "fillet"), of("", "chamfer"));
    // (Along a straight foot: what lies under a quarter round, and under half a square.)
    assert!((round / bevel - (1.0 - std::f64::consts::FRAC_PI_4) / 0.5).abs() < 0.02, "{round} {bevel}");
    assert!((of(on, "fillet") - round).abs() < 1e-3 * round && (of(on, "chamfer") - bevel).abs() < 1e-3 * bevel);
}

/// A grip exactly as wide as the bent bar it swells round, reaching a hair into the bend: said for
/// what it is, with a move that was tried.
#[test]
fn a_grip_as_wide_as_its_bar_says_so() {
    let src = "part p material PLA {\n  f = sweep(ellipse(16,28), along: path([-55,0,-30],[-55,0,0],[55,0,0],[55,0,-30], r: 16))\n  g = add loft(ellipse(28,16), ellipse(28,26), ellipse(28,16), at: [0, 41, 82]) at {x: -41, y: 0, z: 0} along +x\n}\n";
    let m = evaluate(src);
    if let Some(d) = m.diags.iter().find(|d| d.code == "E0520") {
        assert!(d.message.contains("run along each other") && d.fix.as_deref().is_some_and(|f| f.contains("tried: it then builds")), "{d:?}");
    }
}

/// A sum of a length and what lost its unit says which name has none.
#[test]
fn a_name_without_its_unit_is_named() {
    let m = evaluate("param rim = 2 mm in 1..4\nlet t = 1.5\nlet w = rim + t*(10 mm)/(20 mm)\npart p material PLA { b = box(20, 20, h: w) }\n");
    let d = m.diags.iter().find(|d| d.code == "E0319").expect("refused");
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("`t` has no unit")), "{d:?}");
}

/// What a round of radius `r` along the foot of the walls of the floor `floor` of part 0 adds, worked
/// out without the kernel: over each spot of the floor nearer a wall than `r`, the height of a quarter
/// circle at that distance.
fn round_of_a_floor(m: &Model, floor: &str, r: f64) -> f64 {
    round_beside(m, floor, 0, true, r)
}

/// The same beside outline `which` of a flat face, on its inside or its outside.
fn round_beside(m: &Model, floor: &str, which: usize, within: bool, r: f64) -> f64 {
    let b = m.parts[0].body.as_ref().unwrap();
    let k = (0..b.faces.len()).find(|&k| b.faces[k].tag.to_string() == floor).unwrap();
    let mut line: Vec<(f64, f64)> = Vec::new();
    for &c in &b.loops[b.faces[k].loops[which].ix()].coedges {
        let c = &b.coedges[c.ix()];
        let e = &b.edges[c.edge.ix()];
        for i in 0..800 {
            let t = if c.forward { i as f64 / 800.0 } else { 1.0 - i as f64 / 800.0 };
            let p = e.curve.eval(e.t0 + (e.t1 - e.t0) * t);
            line.push((p.x, p.y));
        }
    }
    let sides: Vec<_> = (0..line.len()).map(|i| (line[i], line[(i + 1) % line.len()])).collect();
    let span = |f: fn(&(f64, f64)) -> f64| line.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x), a.1.max(x)));
    let ((x0, x1), (y0, y1)) = (span(|p| p.0), span(|p| p.1));
    let (x0, x1, y0, y1) = if within { (x0, x1, y0, y1) } else { (x0 - r, x1 + r, y0 - r, y1 + r) };
    let n = 500;
    let (dx, dy) = ((x1 - x0) / n as f64, (y1 - y0) / n as f64);
    let mut sum = 0.0;
    for i in 0..n {
        for j in 0..n {
            let (x, y) = (x0 + (i as f64 + 0.5) * dx, y0 + (j as f64 + 0.5) * dy);
            let (mut near, mut inside) = (f64::INFINITY, false);
            for &((ax, ay), (bx, by)) in &sides {
                let (ux, uy) = (bx - ax, by - ay);
                let t = (((x - ax) * ux + (y - ay) * uy) / (ux * ux + uy * uy).max(1e-300)).clamp(0.0, 1.0);
                near = f64::min(near, (x - ax - t * ux).hypot(y - ay - t * uy));
                if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                    inside = !inside;
                }
            }
            if inside == within && near < r {
                sum += r - (r * r - (r - near) * (r - near)).sqrt();
            }
        }
    }
    sum * dx * dy
}

/// A round larger than the bends of a floor's edge, and one that uses up a side of it: as much
/// material as a ball that size leaves in the corner.
#[test]
fn a_floors_round_holds_what_it_should() {
    let dish = "part p material PLA {\n  body = box(80, 50, h: 10)\n  dish = cut spline([-30, 0], [0, -15], [25, -2], [27, 0], [25, 2], [0, 15], h: 6) at {z: 4}\n".to_string();
    let whale = format!("{WHALE}part p material PLA {{\n  body = hull(h: 22)\n  dish = cut hull(grow: -2.4, depth: 19) on body.top\n");
    for (src, r) in [(&dish, 1.0), (&dish, 4.0), (&dish, 6.0), (&whale, 2.0), (&whale, 3.0)] {
        let flat = clean(&format!("{src}}}\n"));
        let m = clean(&format!("{src}  s = fillet dish.floor.edges {r}\n}}\n"));
        let (is, want) = (-took(&m, "s"), round_of_a_floor(&flat, "dish.floor", r));
        assert!((is - want).abs() < 0.01 * want, "{r}: {is} for {want}");
    }
}

/// The rim of an opening that is one closed curve with a sharp corner, and the foot of what stands on
/// a face with that outline: as much as a ball rolled along them takes, or leaves.
#[test]
fn a_round_along_a_closed_curve_with_a_corner() {
    let whale = "polygon([-25, -4], spline([-22, 11], [-14, 18.5], [0, 14.5], [17, 5.5], [29, 5], [33, -3], [24, -16], [5, -23], [-14, -23], [-22, -16])";
    let heart = "polygon([0, -14], spline([12, 0], [14, 9], [7, 14], [2, 11]), [0, 8], spline([-2, 11], [-7, 14], [-14, 9], [-12, 0])";
    for (line, r) in [(whale, 0.8), (whale, 4.0), (heart, 1.5)] {
        for (op, sign) in [("cut", -1.0), ("add", 1.0)] {
            let src = format!("part p material PLA {{\n  b = box(120, 80, h: 20)\n  w = {op} {line}, h: 10) on b.top at {{x: 0, y: 0}}\n");
            let flat = clean(&format!("{src}}}\n"));
            let m = clean(&format!("{src}  s = fillet edges(b.top, w) {r}\n}}\n"));
            let (is, want) = (took(&m, "s") * -sign, round_beside(&flat, "b.top", 1, false, r));
            assert!((is - want).abs() < 0.02 * want, "{op} {r}: {is} for {want}");
        }
    }
}

/// One larger than the bends of a foot turned in on itself: what a ball that size leaves there.
#[test]
fn a_round_at_a_foot_past_its_bends() {
    let src = "part p material PLA {\n  b = box(90, 60, h: 10)\n  w = add spline([-30, -15], [0, -12], [25, -15], [6, 0], [25, 15], [0, 12], [-30, 15], h: 9) on b.top at {x: 0, y: 0}\n";
    let flat = evaluate(&format!("{src}}}\n"));
    for r in [1.0, 3.0, 6.0] {
        let m = evaluate(&format!("{src}  s = fillet edges(b.top, w) {r}\n}}\n"));
        let (is, want) = (-took(&m, "s"), round_beside(&flat, "b.top", 1, false, r));
        assert!((is - want).abs() < 0.02 * want, "{r}: {is} for {want}");
    }
}

/// Beside a rim already rounded, whose round the face runs out into.
#[test]
fn a_hollows_rim_beside_a_rounded_edge() {
    let m = clean("part p material PLA {\n  b = polygon(spline([-40, 0], [0, -30], [40, 0], [0, 30]), h: 20)\n  w = cut polygon([-12, 0], spline([0, 10], [12, 0], [0, -10]), h: 10) on b.top at {x: 0, y: 0}\n  rim = fillet edges(b.top, b) 2\n  s = fillet edges(b.top, w) 0.8\n}\n");
    assert!(took(&m, "s") > 0.0);
}

/// A dish wide enough that its map was coarser than its wall: the water ran out through it.
#[test]
fn a_wide_dish_with_a_thin_wall_holds_its_water() {
    let m = clean("part p material PLA {\n  d = revolve(polygon([0, 0], [100, 0], [100, 25], [99, 25], [99, 2], [0, 2]))\n}\ncheck water_held(p) >= 700 ml\ncheck water_held(p) <= 712 ml\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
}

/// A card lying on the bed is layers thick, not lines wide; standing up it is a wall.
#[test]
fn a_flat_card_is_no_thin_wall() {
    let card = |side: &str| evaluate(&format!("part p material PLA print: {side} {{ b = box(80, 50, h: 0.6) }}\n"));
    assert!(!card("bottom").diags.iter().any(|d| d.code == "W0530"));
    assert!(card("-y").diags.iter().any(|d| d.code == "W0530"));
}

/// What went wrong is said where it did: the side without a unit, and nothing of what waits on it.
#[test]
fn an_angle_from_a_number_without_its_unit() {
    let m = evaluate("param t = 3 mm in 2..4\nlet run = 12\nlet b = atan(t / run)\nlet q = 10 mm * sin(b)\npart p material PLA { b1 = box(20, 20, h: 5 mm + q) }\n");
    let e: Vec<_> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).collect();
    assert!(e.len() == 1 && e[0].fix.as_deref().is_some_and(|f| f.contains("`run` has no unit")), "{e:?}");
}

const EGG: &str = "spline([-30, 0], [-14, -18], [14, -15], [30, 0], [14, 15], [-14, 18]";
const LEAF: &str = "spline([20, 0], [35, -9], [52, 0], [35, 9]";

/// Two curved outlines joined, with a hole or a hollow that takes nothing from the edge: the point
/// where a closed curve starts lies along that edge, and is no corner of it.
#[test]
fn an_edge_round_two_joined_curves_beside_a_hollow() {
    for op in ["chamfer a.bottom.edges 0.6", "chamfer a.bottom.edges 2", "fillet edges(a.top, [a, b]) 1"] {
        let with = |hollow: &str| clean(&format!("part p material PLA {{\n  a = {EGG}, h: 18)\n  b = add {LEAF}, h: 18) at {{x: 0, y: 0, z: 0}}\n{hollow}  s = {op}\n}}\n"));
        let (plain, cut) = (with(""), with("  w = cut cylinder(d: 12, h: 14) on a.top at {x: -5, y: 0}\n"));
        let taken = |m: &Model| {
            let v: Vec<f64> = m.parts[0].features.iter().map(|f| f.volume.unwrap()).collect();
            v[v.len() - 2] - v[v.len() - 1]
        };
        close((taken(&plain) * 1e3).round() / 1e3, (taken(&cut) * 1e3).round() / 1e3);
    }
}

/// A hollow by the outline of the body stands inside it, also once something else has joined its top.
#[test]
fn a_hollow_by_the_bodys_outline_after_something_joined_it() {
    let at = |tail: &str| {
        let m = clean(&format!("let egg = {EGG})\nlet leaf = {LEAF})\npart p material PLA {{\n  a = egg(h: 18)\n{tail}  w = cut egg(grow: -3, depth: 14) on a.top\n}}\n"));
        m.parts[0].features.iter().find(|f| f.name == "w").unwrap().extent.unwrap()
    };
    let (alone, joined) = (at(""), at("  b = add leaf(h: 18) at {x: 0, y: 0, z: 0}\n"));
    assert!(alone.0.distance(joined.0) < 1e-6 && alone.1.distance(joined.1) < 1e-6, "{alone:?} {joined:?}");
}

/// A cone in the mouth of a glass sits on its edge all round; a box on its corner rocks.
#[test]
fn what_sits_on_an_edge_all_round_is_seated() {
    let on = |a: &str, r: &str| {
        let m = evaluate(&format!("part a material PLA {{ b = {a} }}\npart r reference {{ t = {r} }}\ncheck seated(a, r)\n"));
        (m.checks[0].pass, m.checks[0].detail.clone())
    };
    let glass = "tube(od: 70, id: 60, h: 50) at {x: 0, y: 0, z: -44}";
    let cone = "revolve(polygon([0, 0], [24, 0], [44, 20], [0, 20]))";
    let (pass, why) = on(cone, glass);
    assert!(pass == Some(true) && why.contains("along an edge, all round"), "{why}");
    let (pass, why) = on(cone, "tube(od: 70, id: 60, h: 50) at {x: 0, y: 0, z: -44.5}");
    assert!(pass == Some(false) && why.contains("0.5 mm"), "{why}");
    let (pass, why) = on("polygon([0, 0], [20, 20], [0, 40], [-20, 20], h: 60) at {x: 0, y: 30, z: 0} along -y", "box(100, 100, h: 10) at {x: 0, y: 0, z: -10}");
    assert!(pass == Some(false) && why.contains("rocks"), "{why}");
}

const HEART: &str = "polygon([0, -40], spline([30, -10], [38, 14], [20, 28], [4, 20]), [0, 12], spline([-4, 20], [-20, 28], [-38, 14], [-30, -10]))";
const DEE: &str = "polygon([-20, -30], [10, -30], spline([34, -14], [36, 10]), [10, 30], [-20, 30])";
const FISH: &str = "spline([-50, 0], [-47, 14], [-35, 24], [-18, 27], [2, 23], [18, 13], [29, 5], [32, 0], [29, -5], [18, -13], [2, -23], [-18, -27], [-35, -24], [-47, -14])";

/// A pocket by a curved outline, made smaller or larger, whose walls lean: it takes what lies between
/// the same pocket upright at its mouth and at its floor.
#[test]
fn a_leaning_pocket_by_a_curved_outline_made_smaller_or_larger() {
    for (o, grow, draft) in [(HEART, -3.0_f64, 10.0_f64), (HEART, 2.0, 3.0), (DEE, -3.0, 18.0), (DEE, 2.0, 10.0), (EGG_OPEN, -1.0, 10.0)] {
        let took = |grow: f64, draft: f64| {
            let lean = if draft > 0.0 { format!(" draft {draft}") } else { String::new() };
            let m = clean(&format!("let o = {o}\npart p material PLA {{\n  a = box(200, 160, h: 20)\n  b = cut o(grow: {grow}, h: 12) at {{x: 0, y: 0, z: 20}} along -z{lean}\n}}\n"));
            200.0 * 160.0 * 20.0 - volume(&m, "p")
        };
        let floor = grow - 12.0 * draft.to_radians().tan();
        let (lean, wide, narrow) = (took(grow, draft), took(grow, 0.0), took(floor, 0.0));
        let middle = took(0.5 * (grow + floor), 0.0);
        // (Areas go by the square of the offset, all but the corners: Simpson's rule is exact for that.)
        let mean = (wide + 4.0 * middle + narrow) / 6.0;
        assert!(narrow < lean && lean < wide && (lean - mean).abs() < 2e-3 * mean, "{o} {grow} {draft}: {lean} against {mean}");
    }
}
const EGG_OPEN: &str = "spline([-40, 0], [-14, -28], [24, -25], [40, 0], [24, 25], [-14, 28])";

/// A draft that leaves nothing says which would.
#[test]
fn a_draft_too_steep_says_what_fits() {
    let src = |draft: f64| format!("let o = {HEART}\npart p material PLA {{\n  a = o(h: 60) draft {draft}\n}}\n");
    let m = evaluate(&src(30.0));
    let said = rendered(&m, &src(30.0));
    let fits: f64 = said.split("a draft of ").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("{said}"));
    assert_eq!(evaluate(&src(fits)).errors(), 0, "{fits} is said to fit");
}

/// A rim that runs over a crease of a degree or so is rounded all the same, and the line says what of it was left.
#[test]
fn a_rim_over_an_all_but_flat_crease() {
    let rim = |h: f64, t: f64, x: f64| {
        clean(&format!(
            "let o = {FISH}\npart p material PLA {{\n  body = o(h: {h})\n  top = cut polygon([{x}, {h}], spline([{x} + 20, {h} - 2], [18, {t} + 1.5]), [36, {t}], [60, {t}], [60, 60], [{x}, 60], h: 80) at {{x: 0, y: -40, z: 0}} along +y\n  rim = fillet edges(top.side(1), body), edges(body.top, body.side) 0.8\n}}\n"
        ))
    };
    for (h, t, x) in [(26.0, 17.0, -20.0), (28.0, 20.0, -26.0), (30.0, 17.0, -20.0)] {
        let m = rim(h, t, x);
        let v: Vec<f64> = m.parts[0].features.iter().map(|f| f.volume.unwrap()).collect();
        // (A round of 0.8 takes 0.137 mm² off the length of it, some 200 mm.)
        let taken = v[1] - v[2];
        assert!((15.0..45.0).contains(&taken), "{h} {t} {x}: {taken}");
    }
}

/// A load that only slides along the face it is put on is told of, with the face that takes it; one shoved
/// by its edge, or pressing square on, is not.
#[test]
fn a_load_along_its_own_face_is_told() {
    let hook = |on: &str, way: &str| {
        let src = format!("part p material PETG {{\n  a = polygon([0, 0], [40, 0], seat: [40, 30], [10, 30], [10, 60], [0, 60], h: 20)\n}}\nfixed p.a.side(-x)\nload 20 N on {on} toward {way}\ncheck volume(p) > 1\n");
        let m = evaluate(&src);
        m.diags.iter().find(|d| d.code == "W0654").map(|d| d.fix.clone().unwrap())
    };
    // `seat` is where the side that goes on to the next point starts: the ledge. Down on it is right.
    assert!(hook("p.a.side(seat)", "-z").is_none());
    assert!(hook("p.a.side(seat)", "-x").is_some_and(|f| f.contains("bears on `p.a.side(")));
    // (Sideways, or toward where no side of it looks back: a hook pulled that way.)
    assert!(hook("p.a.side(seat)", "-y").is_none() && hook("p.a.side(seat)", "+x").is_none());
    assert!(hook("p.a.side(+x)", "-y").is_none(), "a side by its direction is meant");
}

/// What stands clear of the part below the face it names is told which face lies under it.
#[test]
fn what_stands_on_a_rim_over_a_hollow_is_told_the_floor() {
    let src = "part p material PLA {\n  dish = revolve(polygon([0, 0], [40, 0], [40, 20], [37, 20], [37, 3], [0, 3]))\n  rib = add box(6, 6, h: 4) on dish.top\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "W0511").unwrap_or_else(|| panic!("{}", rendered(&m, src)));
    assert!(d.fix.as_deref().is_some_and(|f| f.contains("17 mm away, is `dish.side(")), "{:?}", d.fix);
}

/// A knob added after the lid was hollowed, and coming through its ceiling: the order is what is wrong.
#[test]
fn what_pokes_into_a_hollow_cut_before_is_told_the_order() {
    let lid = |first: &str, then: &str| {
        let src = format!("part p material PLA print: bottom {{\n  a = cylinder(d: 60, h: 30)\n{first}{then}}}\ncheck printable(p)\n");
        let m = evaluate(&src);
        m.diags.iter().find(|d| d.code == "W0750").map(|d| d.fix.clone().unwrap_or_default())
    };
    let (hollow, knob) = ("  h = cut cylinder(d: 52, h: 26) at {x: 0, y: 0, z: 0}\n", "  k = add cylinder(d: 10, h: 14) at {x: 0, y: 0, z: 22}\n");
    assert!(lid(hollow, knob).is_some_and(|f| f.contains("write `k` above `h`")));
    assert!(lid(knob, hollow).is_none());
}

/// A round where an added shape's flat end pokes out of what it was sunk in: the advice is to sink
/// it deeper, not to give an oval's corners a radius.
#[test]
fn a_round_stopped_by_a_flat_end_that_pokes_out_says_to_sink_it() {
    let at = |z: f64| format!("part p material PLA {{\n  body = ellipsoid(80, 60, h: 50)\n  neck = add loft(ellipse(44, 40), ellipse(30, 28), at: [[26, 0, {z}], [40, 0, 50]])\n  soft = fillet edges(neck, body) 7\n}}\n");
    let m = ploceus_eval::evaluate_in(&at(6.0), None);
    let d = m.diags.iter().find(|d| d.code == "E0904").unwrap_or_else(|| panic!("{:?}", m.diags));
    let fix = d.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("the flat bottom end of `neck` stands out there") && !fix.contains("rect("), "{fix}");
}

/// A turned dome (an arc that ends on the axis) has its flat underside's name like any other
/// `revolve`, as the docs say: `.bottom`, beside the side it is.
#[test]
fn a_turned_dome_has_its_flat_end_by_name() {
    let on = |face: &str| ploceus_eval::evaluate_in(&format!("part p material PLA {{\n  body = revolve(polygon([0, 42], [42, 42], [45, 46], arc([0, 26], r: 49.244, from: 23.965, to: 90)))\n  g = cut cylinder(d: 5, h: 3) on {face} at {{x: 10, y: 0}}\n}}\n"), None);
    for face in ["body.bottom", "body.side(1)", "body.side(-z)"] {
        let m = on(face);
        assert_eq!(m.errors(), 0, "{face}: {:?}", m.diags);
    }
}

/// What stands on the floor is not mounted on it: said, and it is judged as what stands there.
#[test]
fn mounted_on_the_floor_is_put_right() {
    let m = |w: &str| ploceus_eval::evaluate_in(&format!("mounted {w}\npart p material PLA {{\n  body = box(20, 20, h: 10)\n}}\ncheck tip_angle() >= 10\n"), None);
    let told = |w: &str| m(w).diags.iter().any(|d| d.code == "W0655");
    assert_eq!(m("on floor").errors(), 0);
    assert!(told("on floor") && !told("on wall") && !told("on table"));
}

/// A hook with an eye and a mouth is a hook.
#[test]
fn a_hook_with_an_eye_is_no_figure() {
    let src = "part hook material PETG {\n  arm = box(60, 20, h: 6)\n  eye = cut hole(d: 8) on arm.top at {x: 20, y: 0} through\n  mouth = cut box(10, 4, h: 8) at {x: 27, y: 0, z: -1}\n}\n";
    let told = |s: &str| ploceus_eval::evaluate_in(s, None).diags.iter().any(|d| d.code == "W0599");
    assert!(!told(src));
    assert!(told(&src.replace("part hook", "part cat")));
}

/// A round ends tangent to the curved side it runs out on, so the two keep within the tolerance of
/// each other for a few um: where they part is their common end, at every length of the handle.
/// (Anywhere else the outline had a stray point there, and the bevel over it was refused.)
#[test]
fn a_bevel_runs_over_the_end_of_a_round_on_a_curved_side() {
    for e in [65.0, 70.0, 74.5, 75.05, 83.0, 85.0] {
        let src = format!("let e = {e}\npart key material PETG {{\n  grip = spline([e, 0], [e - 5, 10], [e - 20, 13.5], [e - 42, 11], [0, 10], [42 - e, 11], [20 - e, 13.5], [5 - e, 10], [-e, 0], [5 - e, -10], [20 - e, -13.5], [42 - e, -11], [0, -10], [e - 42, -11], [e - 20, -13.5], [e - 5, -10], h: 22) at {{x: 0, y: 0, z: 18}}\n  cup = add cylinder(d: 63.6, h: 40) at {{x: 0, y: 0, z: 0}}\n  blend = fillet edges(cup.side, grip.side) 8\n  crown = chamfer grip.top.edges 2\n}}\n");
        let m = ploceus_eval::evaluate_in(&src, None);
        assert_eq!(m.errors(), 0, "{e}: {:?}", m.diags);
    }
}

/// A dimple's rim that bows over the sphere's own edge by a hair crosses it twice within a few
/// hundredths of a mm: both are found, so a dimple is as good anywhere round a tapered wall.
#[test]
fn a_dimple_is_the_same_all_round_a_taper() {
    for ro in [8.938, 8.946, 8.98, 9.08, 9.146, 9.16] {
        let m = |at: f64| {
            let r = ro - 0.07 * 13.2 + 0.5;
            ploceus_eval::evaluate_in(&format!("part p material PLA {{\n  body = revolve(polygon([0, 0], [{ro}, 0], [{ro} - 1.75, 25], [0, 25]))\n  g = cut sphere(d: 2.2) at {{x: {r}*cos({at}), y: {r}*sin({at}), z: 13.2}}\n}}\n"), None)
        };
        let all = [0.0, 7.0, 120.0].map(m);
        for x in &all {
            assert_eq!(x.errors(), 0, "{ro}: {:?}", x.diags);
            assert!((volume(x, "p") - volume(&all[1], "p")).abs() < 1e-5, "{ro}: {} {}", volume(x, "p"), volume(&all[1], "p"));
        }
    }
}

/// A notch is told a line only where the whole design was built with it: where a wall gets too
/// thin by it, that is said with it. And a cut is to blame only where there is one.
#[test]
fn a_notch_says_what_else_its_line_changes() {
    let src = "part p material PLA {\n  foot = box(40, 30, h: 6)\n  body = add box(20, 10, h: 30) on foot.top\n  soft = chamfer body.edges(along: z) 2\n  root = fillet edges(foot.top, body) 3\n}\n";
    let m = ploceus_eval::evaluate_in(src, None);
    let fix = m.diags.iter().filter(|d| d.code == "W0533").filter_map(|d| d.fix.clone()).collect::<Vec<_>>().join(" ");
    assert!(!fix.contains("If a cut was meant") && !fix.contains("reach past it"), "{fix}");
    assert!(!fix.contains("(tried: it builds)"), "{fix}");
}

/// A side's name may be chosen by `if`, like any other value.
#[test]
fn a_side_is_chosen_by_if() {
    let m = ploceus_eval::evaluate_in("part p material PLA {\n  body = revolve(polygon([0, 0], low: [10, 0], high: [14, 30], [14, 60], [0, 60]))\n  for i in 1..2 {\n    dot[i] = cut cylinder(d: 3, h: 1) on body.side(if i < 2 then low else high) at {x: 0, y: -12, z: 15 + 30*(i - 1)}\n  }\n}\n", None);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
}

/// `side(seat)` is the side from `seat` on: where that is gone, the one that ends there is told.
#[test]
fn a_side_that_is_gone_tells_the_one_before_it() {
    let m = ploceus_eval::evaluate_in("part p material PLA {\n  back = box(40, 10, h: 60)\n  ledge = add polygon([4, 10], [30, 10], lip: [30, 16], seat: [4, 16], h: 40) at {x: 20, y: 0, z: 0} along -x\n}\nload 3 N on p.ledge.side(seat) toward -z\nfixed p.back.bottom\n", None);
    let said: String = m.diags.iter().filter(|d| d.code == "E0641").filter_map(|d| d.fix.clone()).collect();
    assert!(said.contains("the one that ends at `seat` is `p.ledge.side(3)`"), "{said} {:?}", m.diags);
}

/// A line to add goes after a `for` the part ends with, not into it (made again at each turn).
#[test]
fn a_line_to_add_goes_after_the_last_loop() {
    let src = "part p material PLA {\n  a = box(40, 20, h: 5)\n  for i in 1..2 {\n    b[i] = add cylinder(d: 4, h: 8) at {x: 10*i, y: 0, z: 0}\n  }\n}\n";
    let (file, _) = ploceus_lang::parser::parse(src);
    let d = ploceus_lang::Diag::warning("W0755", "x".to_string(), ploceus_lang::Span { start: 5, end: 6 }).path("p".to_string());
    let new = ploceus_eval::fixes::apply_snippet("foot = chamfer a.bottom.edges 0.4", "", &d, src, &file, true).unwrap();
    assert!(new.contains("  }\n  foot = chamfer a.bottom.edges 0.4\n}"), "{new}");
}

/// A chamfer of a top's edges that also takes the foot of a wall beside it says it fills there.
#[test]
fn a_chamfer_says_where_it_fills() {
    let m = clean("part p material PLA {\n  wall = box(10, 40, h: 30)\n  tongue = add box(20, 10, h: 10) at {x: 14, y: 0, z: 0}\n  lead = chamfer tongue.top.edges 1\n}\n");
    let said = &m.parts[0].features.iter().find(|f| f.name == "lead").unwrap().summary;
    assert!(said.contains("1 of them in an inside corner: material is added there"), "{said}");
}

/// A twist turns each level of a part round: its volume stays, also where a bore's cone tip lies
/// in the twisted stretch, off the twist's own axis (the curtain rod end).
#[test]
fn a_twist_keeps_the_volume_past_a_cone_tip() {
    let part = |more: &str| format!("part p material PLA {{\n  body = cylinder(d: 40, h: 80)\n  bore = cut revolve(polygon([0, 0], [12, 0], [12, 25], [0, 37])) at {{x: 0, y: 0, z: 0}}\n  flat = add box(10, 30, h: 80) at {{x: 18, y: 0, z: 0}}\n{more}}}\n");
    let v = volume(&ploceus_eval::evaluate_in(&part(""), None), "p");
    for (from, to) in [(30, 78), (0, 80)] {
        let m = ploceus_eval::evaluate_in(&part(&format!("  swirl = twist(60, along: +z, from: {from}, to: {to})\n")), None);
        assert_eq!(m.errors(), 0, "{:?}", m.diags);
        assert!((volume(&m, "p") - v).abs() < 1e-4 * v, "{from}..{to}: {} != {v}", volume(&m, "p"));
    }
}

/// The round where two balls sit in an egg does not depend on a wedge it never touches (the frog
/// doorstop): the seams of the balls move a hair with it, and lie along the round's own joints.
#[test]
fn a_round_beside_a_seam_does_not_depend_on_what_it_never_touches() {
    for far in [90, 100, 103] {
        let src = format!("part p material PLA {{\n  tongue = polygon([-{0}, 0], [-20, 0], [-20, 24], [-40, 24], [-{0}, 3], h: 46) at {{x: -23, y: 0, z: 0}} along +x\n  body = add ellipsoid(100, 100, h: 94) at {{x: 0, y: 0, z: 14}}\n  eyes = add sphere(d: 32) at {{x: -25, y: -16, z: 54}}, {{x: 25, y: -16, z: 54}}\n  brow = fillet edges(body, eyes) 3.5\n}}\n", far + 46);
        let m = ploceus_eval::evaluate_in(&src, None);
        assert_eq!(m.errors(), 0, "{far}: {:?}", m.diags);
        let sharp = volume(&ploceus_eval::evaluate_in(&src.replace("  brow = fillet edges(body, eyes) 3.5\n", ""), None), "p");
        // (Two rounds of one size on two equal creases: the same everywhere.)
        assert!((volume(&m, "p") - sharp - 346.0).abs() < 60.0, "{far}: {}", volume(&m, "p") - sharp);
    }
}

/// The wall a design is `mounted on` holds it: it is not let go to see whether it stays.
#[test]
fn the_wall_it_is_mounted_on_stays() {
    let m = ploceus_eval::evaluate_in("mounted on wall\npart wall reference { w = box(200, 10, 200) at [0, 5, 0] }\npart a material PLA {\n  b = box(40, 30, h: 40) at [0, -15, 30]\n}\n", None);
    assert!(!rendered(&m, "").contains("`wall`, let go"), "{:?}", m.diags);
}

/// A smooth path is asked for beside its points, not by a shape in place of them.
#[test]
fn a_path_of_a_spline_says_how() {
    let m = ploceus_eval::evaluate_in("part p material PLA {\n  t = sweep(circle(d: 4), path(spline([[0, 0], [10, 5], [20, 0]])))\n}\n", None);
    let fix: String = m.diags.iter().filter(|d| d.code == "E0570").filter_map(|d| d.fix.clone()).collect();
    assert!(fix.contains("smooth: true"), "{:?}", m.diags);
}

/// A `for` counts by ones: `step` there says how to write it.
#[test]
fn a_for_with_a_step_says_how() {
    let m = ploceus_eval::evaluate_in("part p material PLA {\n  a = polygon([for t in -66..66 step 6: [t, 0]], [0, 20], h: 5)\n}\n", None);
    let fix: String = m.diags.iter().filter(|d| d.code == "E0101").filter_map(|d| d.fix.clone()).collect();
    assert!(fix.contains("counts by ones"), "{:?}", m.diags);
}

/// Parts made in a `for` that all overlap something alike are told once, with how many; an
/// `accept` of any of them is for that one.
#[test]
fn overlaps_of_a_loop_are_told_once_and_accepted_by_any_of_them() {
    let src = |more: &str| format!("part rail reference {{ b = box(200, 10, h: 10) }}\nfor i in 1..3 {{\n  part c[i] material PLA {{ b = box(10, 10, h: 10) at {{x: 40*i - 80, y: 3, z: 0}} }}\n{more}}}\n");
    let m = ploceus_eval::evaluate_in(&src(""), None);
    let w: Vec<_> = m.diags.iter().filter(|d| d.code == "W0520").collect();
    assert!(w.len() == 1 && w[0].message.contains("so do 2 more made by this line"), "{w:?}");
    let m = ploceus_eval::evaluate_in(&src("  accept W0520 c[i] \"press fit\"\n"), None);
    assert!(m.diags.iter().all(|d| d.code != "W0591" && d.code != "W0520"), "{:?}", m.diags);
}

/// What is said of a face that is not there: a round cut's wall is pushed the way it is asked
/// for, a face grown over by a later shape is not "cut away".
#[test]
fn a_face_that_is_gone_says_why() {
    let said = |line: &str| {
        let m = ploceus_eval::evaluate_in(&format!("part p material PLA {{\n  plate = cylinder(d: 60, h: 6)\n  flare = add cone(60, 30, h: 14) at {{x: 0, y: 0, z: 6}}\n  seat = cut cylinder(d: 20, h: 14) at {{x: 0, y: 0, z: 8}}\n}}\nfixed p.plate.bottom\n{line}\n"), None);
        m.diags.iter().filter(|d| d.code == "E0641").map(|d| format!("{} {}", d.message, d.fix.clone().unwrap_or_default())).collect::<String>()
    };
    let s = said("load 20 N on p.seat.side(+x) toward +x");
    assert!(s.contains("p.seat.side toward +x"), "{s}");
    let s = said("load 20 N on p.plate.top toward -z");
    assert!(s.contains("`flare` covers it"), "{s}");
}

/// A hole's wall has no way off it, with a point on one side as little as quite round.
#[test]
fn a_height_is_not_over_a_holes_wall() {
    for hole in ["hole(d: 20, depth: 20)", "hole(d: 20, depth: 20, print: teardrop)"] {
        let m = ploceus_eval::evaluate_in(&format!("part p material PLA print: -y {{\n  b = box(50, 50, h: 40)\n  s = cut {hole} on b.top\n}}\nfixed p.b.bottom\nload 20 N on p.s.bore toward +x height 100 mm\n"), None);
        assert!(m.diags.iter().any(|d| d.code == "E0640"), "{hole}: {:?}", m.diags);
    }
}

/// A helix of whole turns is the same side of its axis at every even step: not the line through
/// those (a ridge of 24 turns was taken for one, whatever the pitch).
#[test]
fn a_thread_of_any_whole_number_of_turns_builds() {
    for (pitch, turns) in [(2.0, 25), (3.0, 25), (1.5, 24)] {
        let l = pitch * turns as f64;
        clean(&format!("part s material PETG {{\n  head = cylinder(d: 20, h: 6) at {{x: 0, y: 0, z: {l}}}\n  stem = add thread(d: 12, pitch: {pitch}, l: {l}, real: true) on head.bottom\n}}\n"));
    }
    clean("part n material PETG {\n  b = cylinder(d: 20, h: 54)\n  nut = cut thread(d: 12, pitch: 2, depth: 48, real: true) on b.top\n}\n");
}

/// An outline drawn in: round a notch whose sides come apart (a heart), and past a side shorter
/// than it loses (a moon's blunt tip, a roof's).
#[test]
fn an_outline_drawn_in_rounds_a_notch_and_drops_a_short_side() {
    let inset = |shape: &str, by: f64| {
        let m = ploceus_eval::evaluate(&format!("let o = {shape}\npart a material PLA {{ b = o(h: 1) }}\npart c material PLA {{ b = o(grow: -{by}, h: 1) at {{x: 60, y: 0, z: 0}} }}\n"));
        (volume(&m, "a"), volume(&m, "c"))
    };
    let (a, c) = inset("polygon([0, -11, r: 1.5], arc([5, 3.5], r: 5.6, from: -40.4, to: 153.2), arc([-5, 3.5], r: 5.6, from: 26.8, to: 220.4))", 1.6);
    assert!(c > 0.55 * a && c < 0.7 * a, "{a} {c}");
    let (a, c) = inset("polygon(arc([0, 0], r: 11, from: 48, to: 312), arc([4.5, 0], r: 8.5, from: 290, to: 70))", 1.6);
    assert!(c > 0.2 * a && c < 0.6 * a, "{a} {c}");
    // The roof's sides meet 10/8 of the way up from the eaves' corners: all worked out by hand.
    let (_, c) = inset("polygon([0, 0], [20, 0], [20, 12], [10.5, 20], [9.5, 20], [0, 12])", 2.0);
    let (slope, back) = (8.0_f64 / 9.5, 2.0 * (1.0 + (8.0_f64 / 9.5).powi(2)).sqrt());
    let eaves = 12.0 + 2.0 * slope - back;
    close(c, 16.0 * (eaves - 2.0) + 0.5 * 16.0 * 8.0 * slope);
}

/// What cannot be drawn in says where, and how far it can be.
#[test]
fn an_outline_drawn_in_too_far_says_how_far_it_goes() {
    let m = ploceus_eval::evaluate_in("let o = spline([10, 0], [0, 4], [-10, 0], [0, -4])\npart a material PLA { b = o(grow: -3, h: 2) }\n", None);
    let d = m.diags.iter().find(|d| d.code == "E0321").unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(d.message.contains(" in the outline") && d.fix.as_deref().unwrap_or("").contains("is the most it takes"), "{d:?}");
}

/// Messages that sent an agent the wrong way: a label on a check, `grow:` of an outline that takes
/// a height, a bolt longer than any sold, a screw into a captive nut that "goes into nothing".
#[test]
fn labels_grown_outlines_and_bolts_as_sold() {
    let fix = |src: &str, code: &str| { let m = ploceus_eval::evaluate_in(src, None); m.diags.iter().filter(|d| d.code == code).filter_map(|d| d.fix.clone()).collect::<String>() };
    assert!(fix("part p material PLA { b = box(9, 9, h: 9) }\ncheck width(p) >= 2 \"wide\"\n", "E0102").contains("in a comment"));
    assert!(fix("let o(h) = polygon([0, 0], [9, 0], [0, 9], h: h)\npart p material PLA { b = o(grow: -1, h: 3) }\n", "E0560").contains("named without `(h)`"));
    let src = "part p material PLA {\n  b = box(40, 40, h: 60)\n  bolt = cut hole(M6) on b.top through\n  trap = cut hex(M6 nut, h: 6) on b.bottom\n}\npart cap material PLA {\n  b = box(40, 40, h: 7) at {x: 0, y: 0, z: 60}\n  bolt = cut hole(M6) on b.top through\n}\nhardware M6x65 socket head x1 at cap.bolt nut: p.trap \"bolt\"\n";
    assert!(fix(src, "W0685").contains("M6x70"), "{}", fix(src, "W0685"));
    let m = ploceus_eval::evaluate_in(src, None);
    let d = ploceus_eval::digest::digest(&m, src, "p.weave");
    assert!(d.contains("go into the captive nut in `p.trap`") && !d.contains("go into nothing"), "{d}");
}
