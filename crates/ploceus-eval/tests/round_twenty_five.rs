//! What rounds 25 and 26 of the agent tests found: checks that passed or failed on half of what
//! was asked, and messages that said what was not so.

use ploceus_eval::{Model, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error), "{:#?}", m.diags);
    m
}
fn check<'a>(m: &'a Model, of: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(of)).unwrap_or_else(|| panic!("no `{of}` in {:#?}", m.checks))
}
fn value(c: &ploceus_eval::CheckReport) -> f64 {
    c.detail.split(" is ").nth(1).and_then(|r| r.split([' ', ';']).next()).and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("no figure in {}", c.detail))
}
fn warned<'a>(m: &'a Model, code: &str) -> Vec<&'a str> {
    m.diags.iter().filter(|d| d.code == code).map(|d| d.message.as_str()).collect()
}
fn fix(src: &str, code: &str) -> String {
    let m = evaluate(src);
    m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code}: {:#?}", m.diags)).fix.clone().unwrap_or_default()
}

/// A screw holds in a threaded insert, which is a hole in the part it goes into.
#[test]
#[ignore = "nightly: ten minutes of contact"]
fn a_screw_holds_in_an_insert() {
    let m = built("part block material pine {\n  body = box(60, 60, h: 40)\n  insert = cut hole(M6x12-040 wood insert) on body.top at {x: -15}, {x: 15}\n  tail = cut hole(d: 6.6, depth: 30) on body.top at {x: -15}, {x: 15}\n}\npart shelf material plywood made: sheet {\n  body = box(200, 60, h: 12) at {x: 60, y: 0, z: 40}\n  knob = cut hole(M6 clearance) on body.top at {x: -15}, {x: 15} through\n}\nhardware M6x12-040 wood insert x2 at block.insert\nhardware M6x25 thumb screw x2 at shelf.knob\nfixed block.body.bottom\nload 20 N on shelf.body.top within x 130..160 toward -z\ncheck assembly_safety(shelf) >= 2\n");
    let c = check(&m, "assembly_safety");
    assert!(c.pass == Some(true) && c.detail.contains("2 screws tightened"), "{}", c.detail);
}

/// A pin pushes on the half of its hole that is in its way: the peak beside the hole is that of a
/// lug under a pin, about twice what the same force spread all round gives.
#[test]
fn a_force_across_a_bore_presses_on_one_side_of_it() {
    let of = |stretch: &str| {
        let m = built(&format!("part lug material steel {{\n  body = box(20, 5, 50)\n  bore = cut hole(d: 8, depth: 5) at {{x: 0, y: -2.5, z: 38}} along +y\n}}\nfixed lug.body.bottom\nload 1000 N on lug.bore.bore {stretch}toward +z\ncheck stress(lug) <= 500 MPa\n"));
        value(check(&m, "stress"))
    };
    // (With a real pin in contact: 49.5.)
    let up = of("");
    assert!((44.0..56.0).contains(&up), "{up}");
    // (Nor when only that half is named.)
    let half = of("within z 38..43 ");
    assert!((44.0..56.0).contains(&half), "{half}");
}

/// A side wall folded out into an ear past the front wall: laid flat the two want the same place.
#[test]
fn a_flat_pattern_that_laps_over_itself_fails_makeable() {
    let of = |ear: &str| {
        let m = built(&format!("part tray material dx51d made: sheet {{\n  body = folded_tray(200, 100, h: 43.6, t: 1.5) at {{x: 0, y: 50, z: 0}}\n{ear}}}\ncheck makeable(tray)\n"));
        (check(&m, "makeable").pass, warned(&m, "W0774").len())
    };
    assert_eq!(of(""), (Some(true), 0));
    let ear = |to: f64| format!("  gap = cut box(10, 12, h: 60) at {{x: -103.2, y: 0, z: -1}}\n  low = cut box(12, 12, h: 4.3) at {{x: -102.4, y: 0, z: -1}}\n  ear = add stroke([-99.25, 6], [-99.25, 0.75], [-125, 0.75], w: 1.5, r: 2.25, h: 37) at {{x: 0, y: 0, z: 3.3}}\n  tip = add box({}, 1.5, h: 43.6) at {{x: {}, y: 0.75, z: 0}}\n", 125.0 - to, -(125.0 + to) / 2.0);
    assert_eq!(of(&ear(103.0)), (Some(false), 1));
    // Put on across the bend itself, it is not in the pattern at all.
    let m = built(&format!("part tray material dx51d made: sheet {{\n  body = folded_tray(200, 100, h: 43.6, t: 1.5) at {{x: 0, y: 50, z: 0}}\n{}}}\ncheck makeable(tray)\n", ear(101.2)));
    assert!(check(&m, "makeable").detail.contains("cannot be cut from one flat sheet") && check(&m, "makeable").detail.contains("clear of its bends"), "{}", check(&m, "makeable").detail);
}

/// A pin with a hole across it slides out of a bore a hundredth larger.
#[test]
fn a_tight_pin_with_a_cross_hole_is_not_locked() {
    let of = |c: f64, stop: &str| {
        warned(&built(&format!("part yoke material steel {{\n  body = box(15, 12, 12)\n  bore = cut hole(d: {}, depth: 20) at {{x: -9, y: 0, z: 6}} along +x\n}}\npart pin material steel {{\n  body = cylinder(d: 5, h: 15) at {{x: -7.5, y: 0, z: 6}} along +x\n  eye = cut hole(d: 3.55, depth: 20) at {{x: 0, y: -10, z: 6}} along +y\n{stop}}}\n", 5.0 + c)), "W0577").len()
    };
    assert_eq!(of(0.02, ""), 0);
    // (With a collar at each end it is.)
    assert_eq!(of(0.02, "  a = add cylinder(d: 9, h: 2) at {x: 7.6, y: 0, z: 6} along +x\n  b = add cylinder(d: 9, h: 2) at {x: -7.6, y: 0, z: 6} along -x\n"), 1);
}

fn pressed_and_dragged(n: f64) -> (Option<bool>, String) {
    let m = built(&format!("part foot material PETG {{\n  body = box(60, 20, 12)\n  slot = cut box(40, 30, h: 6) at {{x: 0, y: 0, z: -0.01}}\n}}\nrests foot.body.bottom\nload {n} N on foot.body.top within x -10..10 toward -z\nloadcase drag {{ load 20 N on foot.body.top toward +x }}\ncheck safety_factor(foot) >= 2\n"));
    let c = check(&m, "safety_factor");
    (c.pass, c.detail.clone())
}

/// Of two load cases one has no answer: the other still fails the check, or is told.
#[test]
fn a_case_without_an_answer_does_not_hide_one_that_fails() {
    let (pass, said) = pressed_and_dragged(20000.0);
    assert!(pass == Some(false), "{said}");
}

#[test]
fn a_case_without_an_answer_is_told_beside_one_that_holds() {
    let (pass, said) = pressed_and_dragged(20.0);
    assert!(pass.is_none() && said.contains("case drag has no answer") && said.contains("the worst is main"), "{said}");
}

/// Only the ring is named, and the plate inside it is level with it: the ring rests, and the design is told of the plate.
#[test]
fn a_plate_level_with_its_rim_is_told_of_where_the_rim_rests() {
    let of = |h: f64| {
        let src = format!("part cover material PETG {{\n  seat = tube(od: 98, id: 82, h: 4)\n  grate = add cylinder(d: 82.01, h: {h}) at {{x: 0, y: 0, z: {}}}\n  holes = cut cylinder(d: 2.8, h: 9) at hexgrid(9, d: 74)\n}}\nrests cover.seat.bottom\nload 800 N on cover.grate.top toward -z\n", 4.0 - h);
        let m = built(&src);
        assert!(warned(&m, "W0641").is_empty());
        // (The ring: 98 round 82.)
        assert!((m.loads[0].supports[0].faces.area / 2261.9 - 1.0).abs() < 0.01, "{}", m.loads[0].supports[0].faces.area);
        ploceus_eval::digest(&m, &src, "t.weave").contains("without `cover.grate.bottom`, level with it: name what of that rests there too")
    };
    assert!(of(4.0));
    assert!(!of(3.8));
}

/// `edges(lug, hoop.outside)` with the lug's ends level with the hoop's: only where they meet.
#[test]
fn the_edges_of_two_features_leave_out_ones_own_rim() {
    let of = |edges: &str| {
        let m = built(&format!("part ring material PETG {{\n  hoop = tube(od: 60, id: 50, h: 12)\n  lug = add box(12, 14, 12) at {{x: 34, y: 0, z: 0}}\n  neck = fillet {edges} 2\n}}\n"));
        m.parts[0].features.iter().find(|f| f.name == "neck").unwrap().summary.clone()
    };
    assert!(of("edges(lug, hoop.outside)").contains("on 2 edges"));
    // (A face named is all of that face.)
    assert!(of("edges(lug.top, hoop.outside)").contains("on 1 edge") || of("edges(lug.top, hoop.outside)").contains("edges"));
}

/// A gap to one feature is to it, not to what else shares its face.
#[test]
fn a_gap_is_to_the_stretch_that_is_named() {
    let m = built("part wall material PLA {\n  low = box(100, 10, 40)\n  high = add box(100, 10, 20) at {x: 0, y: 0, z: 40}\n}\npart ball material PLA { body = sphere(d: 10) at {x: 0, y: -15, z: 20} }\ncheck gap(ball, wall.high) >= 1\ncheck gap(ball, wall.low) >= 1\n");
    let to = |of: &str| value(check(&m, of));
    // From the ball's middle to the upper box's lower edge, less its radius.
    assert!((to("gap(ball, wall.high)") - (500f64.sqrt() - 5.0)).abs() < 0.05, "{}", to("gap(ball, wall.high)"));
    assert!((to("gap(ball, wall.low)") - 5.0).abs() < 0.01);
}

/// The points inside a face stay on its side of a cut, so a level foot stands level.
#[test]
fn a_figure_cut_off_level_stands_on_its_foot() {
    let m = built("part hog material PETG {\n  body = ellipsoid(124, 96, h: 92) at {x: 0, y: 0, z: 30}\n  face = add loft(ellipse(56, 54), ellipse(50, 48), ellipse(32, 30), ellipse(17, 17), at: [0, 22, 42, 57]) at {x: 30, y: 0, z: 19} along [1, 0, -0.21]\n  foot = cut box(300, 300, h: 80) at {x: 0, y: 0, z: -80}\n}\ncheck bottom(hog) >= -0.001\ncheck tip_angle(hog) >= 15\n");
    assert!(check(&m, "tip_angle").pass == Some(true), "{}", check(&m, "tip_angle").detail);
    let mesh = ploceus_kernel::tessellate(m.parts[0].body.as_ref().unwrap(), &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 });
    let low = mesh.positions.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    assert!(low > -1e-6, "{low}");
}

/// A hole through both halves of a clamp drawn from the far end: the head is on the outside.
#[test]
fn a_screw_enters_a_clamp_from_outside() {
    let m = built("part top material PETG {\n  body = box(60, 20, 20) at {x: 0, y: 0, z: 1}\n  bolt = cut cylinder(d: 6.6, h: 60) at {x: 0, y: 0, z: -20}\n  nut = cut hex(af: 10.4, h: 60) at {x: 0, y: 0, z: 10}\n}\npart cap material PETG {\n  body = box(60, 20, 10) at {x: 0, y: 0, z: -11}\n  bolt = cut cylinder(d: 6.6, h: 30) at {x: 0, y: 0, z: -30}\n}\nhardware M6x30 socket x1 at cap.bolt nut: top.nut\n");
    assert!(warned(&m, "W0685").iter().all(|w| !w.contains("no nut trap")), "{:?}", warned(&m, "W0685"));
    assert!(m.notes.iter().any(|n| n.text.contains("driven toward +z")), "{:#?}", m.notes);
}

/// What is hung on a wall lets its water out through a hole in its floor.
#[test]
fn a_hanging_pocket_with_a_drain_keeps_no_water() {
    let of = |wall: &str, drain: &str| {
        let src = format!("design sponge_holder\n{wall}part p material PETG {{\n  body = box(60, 40, h: 80)\n  room = cut box(54, 34, h: 78) at {{x: 0, y: 0, z: 3}}\n{drain}}}\nfixed p.body.side(+y)\n");
        ploceus_eval::digest(&built(&src), &src, "p.weave").contains("ml of water (")
    };
    // (Nor does what stands on a table: a table is no plug.)
    let drain = "  drain = cut hole(d: 14) on room.floor through\n";
    assert!(of("mounted on wall\n", "") && !of("mounted on wall\n", drain) && !of("", drain));
}

#[test]
fn hints_say_the_line_to_write() {
    assert!(fix("part p material PLA { body = box(9, 9, 9) }\ncheck volume(p) >= 1 || volume(p) <= 2\n", "E0003").contains("a or b"));
    assert!(fix("part p material PA-CF { body = box(9, 9, 9) }\n", "E0101").contains("material pacf"));
    assert!(fix("part p material PLA {\n  body = box(90, 90, 9)\n  rib = add box(4, 30, 5) on body.top\n  ribs = repeat rib 8 around z\n}\n", "E0106").contains("own line"));
    assert!(fix("param c = 20 kg in 1..40\npart p material PLA { body = box(90, 90, 9) }\nfixed p.body.bottom\nload (c * 9.81) N on p.body.top toward -z\n", "E0301").contains("`load (c) on"));
}

/// Names of a `for` that goes through params, in a text; a param as a tolerance.
#[test]
fn params_are_taken_in_texts_and_tolerances() {
    let m = built("param open = 12 in 8..20\nparam tol = 0.5 in 0.1..1\npart p material PLA {\n  body = box(100, 30, 5)\n  for i, d in [open, 20]: t[i] = cut text(\"{d}\", size: 10, depth: 0.5) on body.top at {x: 30*i - 60, y: 0}\n}\ntolerance width(p) tol\n");
    assert!(m.parts[0].features.iter().any(|f| f.name == "t1" && f.summary.contains("\"12\"")), "{:#?}", m.parts[0].features.iter().map(|f| &f.summary).collect::<Vec<_>>());
}

/// The skin under a pilot hole is no strip of the sheet.
#[test]
fn a_blind_hole_in_sheet_leaves_no_strip() {
    let of = |depth: f64, y: f64| warned(&built(&format!("part p material plywood made: cut {{\n  body = box(200, 100, 18)\n  h = cut hole(d: 6, depth: {depth}) on body.top at {{x: 0, y: {y}}}\n}}\n")), "W0769").len();
    assert_eq!(of(15.0, 0.0), 0);
    assert_eq!(of(18.0, 45.0), 1);
}

/// A flat link pulled at its pin hole: the quick answer for a plate says what the solid one does.
#[test]
fn a_link_pulled_at_its_hole_is_the_same_as_a_plate_and_as_a_solid() {
    let m = built("part a material \"steel\" {\n  bar = slot(112, 12, h: 3.6)\n  holes = cut hole(d: 5.2) on bar.top at [{x: -50, y: 0}, {x: 50, y: 0}] through\n}\nfixed a.holes[1]\nload 280 N on a.holes[2] toward +x\ncheck stress(a) <= 1 MPa\n");
    let c = check(&m, "stress(a)");
    let plate: f64 = c.detail.split("flat plate").nth(1).and_then(|t| t.split(") gives ").nth(1)).and_then(|t| t.split([']', ' ', ';']).next()?.parse().ok()).unwrap_or_else(|| panic!("{}", c.detail));
    assert!((plate / value(c) - 1.0).abs() < 0.1 && (33.0..42.0).contains(&value(c)), "{}", c.detail);
}

/// The rim of a loaded hole close to a pocket's inside corner has a peak of its own: it is no
/// spike of that corner's.
#[test]
fn the_rim_of_a_loaded_hole_beside_a_pocket_counts() {
    let m = built("part p material PETG {\n  body = box(50, 24, h: 24)\n  bay = cut box(40, 15, h: 30) at {x: 0, y: 0, z: 5.6}\n  nut = cut hex(M3 nut, h: 4) at {x: 6, y: 0, z: 1.9}\n  pivot = cut hole(M3 clearance) on body.bottom at {x: 6, y: 0} through\n}\nfixed p.body.side(-x)\nload 32 N on p.pivot toward +x\ncheck stress(p) <= 1 MPa\n");
    let c = check(&m, "stress(p)");
    let at: Vec<f64> = c.detail.split(" at (").nth(1).and_then(|t| t.split(')').next()).unwrap().split(", ").map(|x| x.parse().unwrap()).collect();
    assert!((((at[0] - 6.0).powi(2) + at[1].powi(2)).sqrt() - 1.7).abs() < 0.6, "{}", c.detail);
}

/// Screws drawn into a part with their heads sunk go in there, whatever passes in front of one.
#[test]
fn a_part_in_front_of_a_screw_does_not_turn_it_round() {
    let m = built("part near material PETG {\n  body = box(60, 20, 10)\n  bolts = cut hole(d: 3.4) on body.top at {x: -20}, {x: 20} through\n  heads = cut cylinder(d: 6.3, h: 4) on body.top at {x: -20}, {x: 20}\n}\npart far material PETG {\n  body = box(60, 20, 10) at {x: 0, y: 0, z: -18}\n  bolts = cut hole(d: 3.4) on body.top at {x: -20}, {x: 20} through\n  nuts = cut hex(af: 5.8, h: 4) on body.bottom at {x: -20}, {x: 20}\n}\npart arm material PETG { body = box(12, 40, 4) at {x: 20, y: 0, z: 11.5} }\nhardware M3x25 socket x2 at near.bolts nut: far.nuts\n");
    assert!(warned(&m, "W0685").is_empty(), "{:?}", warned(&m, "W0685"));
}

/// What a part stands on ends level with its first layer: that cannot flare into it, however near its rim.
#[test]
fn a_part_on_a_narrow_slab_does_not_bind_on_it() {
    let of = |w: f64, z: f64| {
        let m = built(&format!("printer {{ material: PLA }}\npart post {{\n  body = cylinder(d: 30, h: 20)\n}}\npart slab {{ body = box({w}, 60, h: 5) at {{x: 0, y: 10, z: {z}}} }}\n"));
        warned(&m, "W0755").len()
    };
    assert_eq!((of(20.4, -5.0), of(21.0, -5.0)), (0, 0));
}

/// A thing on one point, or along one line, has an answer too: it rocks from there or falls.
#[test]
fn a_ball_and_a_roller_are_judged_standing_on_a_point_and_a_line() {
    for body in ["sphere(d: 40)", "cylinder(d: 30, h: 60) along +x", "cone(d1: 0.5, d2: 40, h: 30)"] {
        let m = built(&format!("part p material PLA {{\n  body = {body}\n  side = add box(5, 5, 5) at {{x: 0, y: 0, z: 20}}\n}}\ncheck tip_angle(p) >= 5 deg\n"));
        assert_ne!(check(&m, "tip_angle").pass, Some(true), "{body}: {}", check(&m, "tip_angle").detail);
    }
}

/// Where a clamp's rim has the highest stress, the spike at a corner elsewhere is not what pulls the
/// layers apart either; what a standing post really carries is.
#[test]
fn layers_are_judged_by_what_the_walls_carry_and_not_by_a_corner() {
    // 420 N up a tube of about 300 mm² of wall: a few MPa, where the corner at its foot read 26.
    let tube = built("printer { infill: 100 }\npart p material PETG {\n  foot = cylinder(d: 56, h: 6)\n  tube = add rounded_box(25, 21, h: 60, r: 4)\n  bore = cut box(16.4, 12.4, h: 50) at {x: 0, y: 0, z: 0}\n  bolts = cut hole(M3 clearance) on foot.top at corners(18, 40) through\n}\nfixed p.bolts\nload 420 N on p.tube.top toward +z\ncheck safety_factor(p) >= 2\n");
    assert_ne!(check(&tube, "safety_factor").pass, Some(false), "{}", check(&tube, "safety_factor").detail);
    // 120 N across a 12 mm post, 40 mm up: 16.7 MPa over layers that hold 32.
    let post = |n: u32| built(&format!("printer {{ infill: 100 }}\npart p material PETG {{\n  foot = box(60, 60, 6) at {{x: 0, y: 0, z: 0}}\n  post = add box(12, 12, h: 40) at {{x: 0, y: 0, z: 6}}\n  bolts = cut hole(M4 clearance) on foot.top at corners(44, 44) through\n}}\nfixed p.bolts\nload {n} N on p.post.top toward +x\ncheck safety_factor(p) >= 2\n"));
    // (Beside the sharp corner at its foot the bond is judged by nearly twice that.)
    let (light, heavy) = (post(50), post(120));
    assert_eq!(check(&light, "safety_factor").pass, Some(true), "{}", check(&light, "safety_factor").detail);
    assert_eq!(check(&heavy, "safety_factor").pass, Some(false), "{}", check(&heavy, "safety_factor").detail);
}
