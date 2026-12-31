//! What the designs of round 13 wanted to write and could not, or got a wrong answer for.

use ploceus_eval::{Model, digest, evaluate};

fn built(src: &str) -> (Model, String) {
    let m = evaluate(src);
    let said = digest(&m, src, "t.weave");
    assert_eq!(m.errors(), 0, "{said}");
    (m, said)
}

fn volume(m: &Model, i: usize) -> f64 {
    ploceus_kernel::tessellate(m.parts[i].body.as_ref().unwrap(), &Default::default()).volume()
}

const POST: &str = "part p material PETG {\n  body = box(60, 40, h: 10)\n  post = add box(10, 10, h: 40) on body.top\n}\nfixed p.body.bottom\n";

#[test]
fn a_load_goes_on_several_faces_at_once() {
    let two = "part p material PETG {\n  body = box(60, 40, h: 10)\n  post = add box(10, 10, h: 20) on body.top at [{x: -20}, {x: 20}]\n}\nfixed p.body.bottom\nload 20 N on p.post[1].top, p.post[2].top toward -z\ncheck safety_factor(p) >= 2\n";
    let (m, said) = built(two);
    assert_eq!(m.loads.iter().map(|c| c.loads.len()).sum::<usize>(), 1, "{said}");
    assert!(said.contains("p.post[1].top and p.post[2].top"), "{said}");
    // Of two parts it is two loads: say so.
    let m = evaluate("part a material PLA { b = box(10, 10, 10) }\npart c material PLA { b = box(10, 10, 10) at {x: 30} }\nload 20 N on a.b.top, c.b.top toward -z\n");
    assert!(m.errors() > 0);
}

/// Two boxes with one flat top between them, one of 30 by 6 and one of 6 by 30, over each other in a corner. The face goes
/// by the first one's name, and the other's stands for its own stretch of it. (Named together, the load went on that stretch alone, or by
/// how the two were ordered on all of it.)
#[test]
fn a_load_on_faces_that_are_one_goes_on_all_that_is_named() {
    let on = |what: &str| {
        let (m, said) = built(&format!("part s material s235 {{\n  foot = box(44, 44, h: 10)\n  a = add box(30, 6, h: 30) at {{x: 0, y: -12, z: 10}}\n  b = add box(6, 30, h: 30) at {{x: -12, y: 0, z: 10}}\n}}\nfixed s.foot.bottom\nload 6 kN on {what} toward +z\ncheck stress(s) <= 235 MPa\n"));
        // (That the solver was given the same: it says so where it is turned otherwise.)
        assert_eq!(m.checks[0].pass, Some(true), "{what}: {said} {}", m.checks[0].detail);
        let f = m.loads[0].loads[0].faces.clone().expect("on faces");
        (f.area, f.centroid.x, f.centroid.y, f.mesh_area())
    };
    let near = |what: &str, want: (f64, f64, f64)| {
        let got = on(what);
        assert!((got.0 - want.0).abs() < 0.2 && (got.1 - want.1).abs() < 0.02 && (got.2 - want.2).abs() < 0.02 && (got.3 - got.0).abs() < 0.2, "{what}: {got:?} not {want:?}");
    };
    let both = 5.0 + 1.0 / 3.0;
    near("s.a.top, s.b.top", (324.0, -both, -both));
    near("s.b.top, s.a.top", (324.0, -both, -both));
    near("s.a.top, s.b.top, s.a.top", (324.0, -both, -both));
    near("s.b.top", (180.0, -12.0, 0.0));
    // A stretch of a stretch: what is in both.
    near("s.b.top within y 0..40", (90.0, -12.0, 7.5));
}

#[test]
fn loads_that_cancel_or_only_drag_are_told() {
    let both = format!("{POST}load 120 N on p.post.side(+x) toward +x\nload 120 N on p.post.side(+x) toward -x\ncheck safety_factor(p) >= 2\n");
    assert!(built(&both).0.diags.iter().any(|d| d.code == "W0648"));
    let one = format!("{POST}load 120 N on p.post.side(+x) toward +x\nload 120 N on p.post.side(-x) toward -x\ncheck safety_factor(p) >= 2\n");
    assert!(!built(&one).0.diags.iter().any(|d| d.code == "W0648"));
    assert!(built(&format!("{POST}load 100 N on p.post.side(+x) toward -z\n")).1.contains("drags on it"));
    assert!(!built(&format!("{POST}load 100 N on p.post.side(+x) toward -x\n")).1.contains("drags on it"));
}

#[test]
fn a_named_side_is_a_face_in_a_precision_line() {
    let (m, said) = built("part p material al6061 made: machined {\n  body = polygon([0,0], heel: [40,0], toe: [40,20], [0,20], h: 10)\n}\ndatum A p.body.side(toe)\ntolerance p.body.side(heel) flatness 0.05\nfinish p.body.side(heel) Ra 1.6\n");
    assert_eq!(m.diags.len(), 0, "{said}");
}

#[test]
fn loops_count_with_two_and_below_nothing() {
    let (m, _) = built("for i in 1..2, j in 1..2: part b[i][j] material PETG { body = box(10, 10, h: 5) at {x: i*20, y: j*20} }\npart q material PETG {\n  body = box(60, 60, h: 5) at {x: 100}\n  for i in 0..2, j in 0..2 if i != j { h[i][j] = cut hole(d: 3) on body.top at {x: 80 + i * 15, y: (j - 1) * 15} through }\n}\n");
    let names: Vec<&str> = m.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["b1_1", "b1_2", "b2_1", "b2_2", "q"]);
    assert_eq!(m.parts[4].features.iter().filter(|f| f.name.starts_with('h')).count(), 6);
    let m = evaluate("part p material PETG {\n  body = box(60, 40, h: 10)\n  for i in -2..2: up[i] = cut hole(d: 3) on body.top at {x: i * 10} through\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0303"), "{:?}", m.diags);
}

#[test]
fn an_outline_of_a_function_takes_its_height() {
    let (m, _) = built("part p material PLA {\n  let wing(s) = polygon([0,0], [s*20,0], [s*20,10], [0,10])\n  body = box(60, 40, h: 10)\n  w = add wing(1, h: 3) on body.top\n}\n");
    assert!((volume(&m, 0) - 24000.0 - 600.0).abs() < 1.0, "{}", volume(&m, 0));
}

#[test]
fn a_tilted_plate_in_the_air_is_as_thick_as_written() {
    let (m, _) = built("part p material PLA {\n  w = box(20, 40, h: 3) at {z: 30} tilt 40 toward +x\n}\n");
    assert!((volume(&m, 0) - 2400.0).abs() < 1.0, "{}", volume(&m, 0));
}

#[test]
fn a_set_screw_stands_out_of_a_short_hole() {
    for kind in ["set screw", "threaded rod"] {
        let (m, said) = built(&format!("part p material al6061 made: machined {{\n  body = box(60, 40, h: 30)\n  stud = cut hole(M6 tap, depth: 17) on body.top\n}}\nhardware M6x40 {kind} x1 at p.stud\n"));
        assert!(!m.diags.iter().any(|d| d.code == "W0588"), "{said}");
        assert!(said.contains("stands out") || said.contains(" out"), "{said}");
    }
}

#[test]
fn a_lock_nut_fits_its_own_trap() {
    let (_, said) = built("part spool material PETG {\n  body = box(20, 30, h: 16)\n  bore = cut hole(M3 clearance) on body.top through\n  trap = cut nut_trap(M3 lock nut) on body.bottom\n}\nhardware M3x20 socket x1 at spool.bore nut: spool.trap\n");
    assert!(!said.contains("a trap for an M3 lock nut"), "{said}");
}

#[test]
fn a_tube_swept_straight_is_flat_and_welds() {
    let (m, said) = built("part a material s235 { tube = sweep(rect(30, 30), path([0,0,0],[200,0,0])) }\npart b material s235 { tube = sweep(rect(30, 30), path([100,15,0],[100,200,0])) }\nweld b to a fillet 3 mm\n");
    assert!(!m.diags.iter().any(|d| d.code == "E0645"), "{said}");
    let body = m.parts[0].body.as_ref().unwrap();
    let flat = (0..body.faces.len()).filter(|&f| matches!(body.surface_of(ploceus_kernel::topo::FaceId(f as u32)), ploceus_geom::Surface::Plane { .. })).count();
    assert_eq!(flat, 6);
}

#[test]
fn a_passing_bend_past_what_the_material_takes_is_told() {
    let _turn = ploceus_eval::sim::fea::test_turn();
    let at = |mm: f64| format!("part clip material petg {{\n  base = box(12, 20, 3)\n  arm = add box(3, 20, 40) on base.top\n}}\nfixed clip.base.bottom\nload {mm} mm on clip.arm.side(+x) toward +x within z 38..43\ncheck flex(clip) <= 25 mm\n");
    assert!(built(&at(13.0)).0.diags.iter().any(|d| d.code == "W0649"));
    assert!(!built(&at(1.0)).0.diags.iter().any(|d| d.code == "W0649"));
}

#[test]
fn a_peak_is_said_by_the_names_of_its_faces() {
    let _turn = ploceus_eval::sim::fea::test_turn();
    let (_, said) = built(&format!("printer {{ infill: 100 }}\n{POST}load 100 N on p.post.side(-x) toward +x within z 45..50\ncheck stress(p) <= 100 MPa\n"));
    let line = said.lines().find(|l| l.contains("stress(p) is")).unwrap_or_else(|| panic!("{said}"));
    assert!(line.contains("`body.top`") || line.contains("`post.side("), "{line}");
}

#[test]
fn a_welded_frame_of_tubes_gets_an_answer() {
    let _turn = ploceus_eval::sim::fea::test_turn();
    // Two rails with rungs between them: a ladder of square tube, more parts than a dozen.
    let src = "for i in 1..2: part rail[i] material s235 {\n  tube = rounded_box(30, 30, h: 900, r: 4) at {x: 0, y: i * 330, z: 0} along +x\n  hollow = cut rounded_box(26, 26, h: 900, r: 2) at {x: 0, y: i * 330, z: 0} along +x\n}\nfor i in 1..11: part rung[i] material s235 {\n  tube = rounded_box(30, 30, h: 300, r: 4) at {x: i * 75, y: 345, z: 0} along +y\n  hollow = cut rounded_box(26, 26, h: 300, r: 2) at {x: i * 75, y: 345, z: 0} along +y\n}\nfor i in 1..11, j in 1..2: weld rung[i] to rail[j] fillet 2 mm\nfixed rail1.tube.bottom\nfixed rail2.tube.bottom\nload 300 N on rung6.tube.side(+x) toward -z\ncheck weld_safety(rung6) >= 1.5\n";
    let (m, said) = built(src);
    let line = said.lines().find(|l| l.contains("weld_safety(rung6)")).unwrap_or_else(|| panic!("{said}"));
    assert!(line.contains("pass  weld_safety(rung6)"), "{line}\n{:?}", m.diags);
}

#[test]
fn a_force_on_faces_that_look_different_ways_needs_its_way() {
    let with = |way: &str| evaluate(&format!("part a material PETG {{ p = box(80, 20, h: 6) }}\nfixed a.p.side(-x)\nload 30 N on a.p.top, a.p.side(+x) {way}\n"));
    assert!(with("").diags.iter().any(|d| d.code == "E0642"));
    assert_eq!(with("toward -z").errors(), 0);
}

/// The middle of a fork's end is in the gap. A load at that point went on whichever prong the mesh had nearest: the same prong bent
/// 0.6 mm printed solid and 0.17 printed hollow. It rests on both, as over the whole face: 0.32 mm by hand.
#[test]
fn a_load_at_a_point_in_a_gap_rests_on_both_sides_of_it() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let of = |y: f64| {
        let m = ploceus_eval::evaluate(&format!(
            "printer {{ material: PLA, infill: 100 }}\npart hook print: -y {{\n  plate = box(4, 40, h: 30)\n  arm = add box(18, 9, h: 60) on plate.side(+x) at {{z: 15}}\n  fork = cut box(6, 9, h: 50) on arm.top\n}}\nfixed hook.plate.side(-x)\nload 10 N at hook.arm.top toward -z\ncheck deflection(hook, at: {{x: 62, y: {y}, z: 15}}) <= 2 mm\n"
        ));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = &m.checks[0].detail;
        d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let (a, b) = (of(6.0), of(-6.0));
    assert!((0.29..0.35).contains(&a) && (a - b).abs() < 0.01, "{a} and {b} mm");
}

/// The middle of four posts' tops is in the air, and nearest to it is the plate they stand on. The load went there: 3.4 MPa, and
/// nothing moved. By hand 183 MPa at each post's root.
#[test]
fn a_load_at_the_middle_of_several_tops_is_on_the_tops() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let m = ploceus_eval::evaluate("part p material s355 {\n  base = box(80, 80, h: 12)\n  posts = add cylinder(d: 10, h: 60) on base.top at corners(60, 60)\n}\nfixed p.base.bottom\nload 1200 N at p.posts.top toward +x\ncheck stress(p) <= 100 MPa\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let d = &m.checks[0].detail;
    let got = d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"));
    assert!((175.0..205.0).contains(&got), "{got} MPa");
}

/// Of two pads the outer one is level with a block, and one face with it: the bend `at` both was read at the inner one alone,
/// 0.13 mm where the middle of the beam moves more and its end 2.7.
#[test]
fn the_bend_at_faces_counts_what_is_level_with_a_neighbour() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let bend = |pads: &str, on: &str| {
        let m = ploceus_eval::evaluate(&format!("part p material s355 {{\n  beam = box(200, 20, h: 14) at {{x: 100, y: 0, z: 0}}\n  stop = add box(10, 20, h: 10) at {{x: 180, y: 0, z: 14}}\n  {pads}\n}}\nfixed p.beam.side(-x)\nload 1000 N on p.beam.side(+x) toward -z\ncheck deflection(p, at: {on}) <= 0.1 mm\n"));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = &m.checks[0].detail;
        d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    assert!(bend("pads = add box(10, 20, h: 10) on beam.top at row(2, 140)", "p.pads.top") > 1.0);
    // The outer one by itself is where it is.
    let (own, there) = (bend("pad = add box(10, 20, h: 10) at {x: 170, y: 0, z: 14}", "p.pad.top"), bend("pad = add box(10, 20, h: 10) at {x: 170, y: 0, z: 14}", "{x: 170, y: 0, z: 24}"));
    assert!((own - there).abs() < 0.02 && own > 1.5, "{own} {there}");
}

/// What bends says whose stiffness it took.
#[test]
fn a_bend_names_the_material_and_how_stiff_it_is() {
    let _one = ploceus_eval::sim::fea::test_turn();
    for (material, said) in [("s355", "; Steel S355, 210 GPa stiff"), ("PLA", " GPa stiff along its layers and ")] {
        let m = ploceus_eval::evaluate(&format!("part p material {material} {{\n  beam = box(60, 10, h: 4) at {{x: 30, y: 0, z: 0}}\n}}\nfixed p.beam.side(-x)\nload 2 N on p.beam.side(+x) toward -z\ncheck deflection(p) <= 2 mm\n"));
        assert!(m.checks[0].detail.contains(said), "{}", m.checks[0].detail);
    }
}

/// A row of posts, or of holes, named whole: a load `at` it is at the middle of all of them, 100 mm out. It was put at the first
/// one and solved on all, and the answer refused as a fault of the solver.
#[test]
fn a_load_at_a_row_is_on_all_of_it() {
    let _one = ploceus_eval::sim::fea::test_turn();
    for (row, name) in [("posts = add cylinder(d: 10, h: 20) on beam.top at row(2, 160)", "p.posts"), ("holes = cut hole(8) on beam.side(-y) at row(2, 160) through", "p.holes.bore")] {
        let of = |how: &str| {
            let m = ploceus_eval::evaluate(&format!("part p material s355 {{\n  beam = box(200, 20, h: 14) at {{x: 100, y: 0, z: 0}}\n  {row}\n}}\nfixed p.beam.side(-x)\nload 1000 N {how} {name} toward -z\ncheck deflection(p) <= 5 mm\n"));
            assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
            let d = &m.checks[0].detail;
            d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
        };
        let (at, on) = (of("at"), of("on"));
        assert!((1.1..1.3).contains(&at) && (at - on).abs() < 0.02 * on, "{name}: {at} and {on} mm");
    }
}

/// The middle of a U's top is in the air between its arms. A load there went on the web, the nearest of it: 0.019 mm for 0.106, and
/// 1950 MPa for 73 in the web's edge. It rests on all of the U, as `on` has it. (In the middle of a plate's hole it still rests all round the hole.)
#[test]
fn a_load_at_the_middle_of_a_u_is_on_its_arms_too() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let of = |how: &str, plate: &str| {
        let m = ploceus_eval::evaluate(&format!("part u material s355 {{\n{plate}\n}}\nfixed u.p.side(-x)\nload 500 N {how} u.p.top toward -z\ncheck deflection(u) <= 5 mm\n"));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = &m.checks[0].detail;
        d.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let u = "  p = polygon([0, -30], [50, -30], [50, -20], [10, -20], [10, 20], [50, 20], [50, 30], [0, 30], h: 5)";
    let (at, on) = (of("at", u), of("on", u));
    assert!((at - on).abs() < 0.03 * on && on > 0.09, "{at} and {on} mm");
    // A plate of 100 by 60 with a hole in its middle bends less by a load at that than by one all over it, which reaches the far end.
    let holed = "  p = box(100, 60, h: 10)\n  eye = cut hole(d: 16) on p.top through";
    let (at, on) = (of("at", holed), of("on", holed));
    assert!(at < 0.95 * on && at > 0.7 * on, "{at} and {on} mm");
}
