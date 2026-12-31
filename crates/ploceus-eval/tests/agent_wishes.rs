//! What agents reached for and the language did not have, or read another way: the same lines
//! for each number, one set of points for posts and their holes, ovals, a wall that only pushes,
//! water under a shoulder, a thin wall pushed on.

use ploceus_eval::{Model, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    let said: Vec<String> = m.diags.iter().map(|d| format!("{} {}", d.code, d.message)).collect();
    assert_eq!(m.errors(), 0, "{said:?}\n{src}");
    m
}

fn volume(m: &Model, k: usize) -> f64 {
    ploceus_kernel::mass::mass_props(m.parts[k].body.as_ref().unwrap()).volume
}

fn detail<'a>(m: &'a Model, text: &str) -> &'a str {
    let c = m.checks.iter().find(|c| c.text.starts_with(text)).unwrap_or_else(|| panic!("no {text}"));
    &c.detail
}

#[test]
fn lines_for_each_number_make_parts_joints_checks_and_text() {
    let ring = |from: usize| {
        format!(
            "let n = 3\npart base material PLA {{\n  plate = cylinder(d: 80, h: 4)\n}}\nfor i in {from}..n {{\n  part roller[i] material PLA {{\n    body = cylinder(d: 16, h: 10) at {{x: 25 * cos(i * 120), y: 25 * sin(i * 120), z: 5}}\n    mark = cut text(\"{{i}}\", size: 5, depth: 0.6) on body.top\n  }}\n}}\nassembly {{\n  for i in {from}..n {{ roller[i] hinge +z at {{x: 25 * cos(i * 120), y: 25 * sin(i * 120), z: 5}} continuous }}\n}}\nfor i in {from}..n {{ check gap(roller[i], base) >= 0.5 }}\ncheck gap(roller[2], roller[3]) >= 10\n"
        )
    };
    let m = built(&ring(1));
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["base", "roller1", "roller2", "roller3"]);
    assert_eq!(m.checks.len(), 4);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
    assert!(detail(&m, "gap(roller3, base)").contains("roller3"), "{:?}", m.checks);
    assert!(m.parts[1].features[1].summary.contains("\"1\""), "{}", m.parts[1].features[1].summary);
    // The same lines for other numbers: nothing kept from the last build is taken for them.
    let m = built(&ring(2));
    assert_eq!(m.parts.len(), 3);
    assert!(m.parts[1].features[1].summary.contains("\"2\""), "{}", m.parts[1].features[1].summary);
}

#[test]
fn the_points_the_posts_were_made_with_put_one_hole_in_each() {
    for center in ["", ", center: {x: -10}"] {
        let m = built(&format!("let pts = corners(58, 40{center})\npart p material PLA {{\n  floor = box(100, 60, h: 2)\n  posts = add cylinder(d: 6, h: 6) on floor.top at pts\n  pilot = cut hole(d: 2, depth: 5) on posts.top at pts\n}}\n"));
        assert!(m.parts[0].features[2].summary.contains("x4"), "{}", m.parts[0].features[2].summary);
        assert!(m.diags.is_empty(), "{:?}", m.diags);
    }
    // A pattern meant for each post's own top still goes on each.
    let m = built("part p material PLA {\n  floor = box(100, 60, h: 2)\n  posts = add box(16, 16, h: 6) on floor.top at corners(58, 40)\n  pilot = cut hole(d: 2, depth: 5) on posts.top at corners(8, 8)\n}\n");
    assert!(m.parts[0].features[2].summary.contains("x16"), "{}", m.parts[0].features[2].summary);
}

#[test]
fn an_ellipse_is_an_outline_like_any_other() {
    let m = built("part a material PLA { e = ellipse(40, 20, h: 10) }\npart b material PLA { e = loft(ellipse(20, 14), ellipse(30, 22), ellipse(12, 10), at: [0, 40, 90]) at {x: 60, y: 0, z: 0} }\npart c material PLA { e = sweep(ellipse(24, 14), along: path([0, 0, 0], [0, 0, 50])) at {x: 120, y: 0, z: 0} }\npart d material PLA { e = ellipse(40, 20, flat: 10, h: 10) at {x: 180, y: 0, z: 0} }\n");
    let area = std::f64::consts::PI * 20.0 * 10.0;
    assert!((volume(&m, 0) / (area * 10.0) - 1.0).abs() < 1e-3, "{}", volume(&m, 0));
    assert!((volume(&m, 2) / (std::f64::consts::PI * 12.0 * 7.0 * 50.0) - 1.0).abs() < 1e-3, "{}", volume(&m, 2));
    // Cut through its middle: half of it.
    assert!((volume(&m, 3) / (area * 5.0) - 1.0).abs() < 1e-3, "{}", volume(&m, 3));
    assert_eq!(evaluate("part a material PLA { e = ellipse(40, 20, flat: 20, h: 10) }\n").errors(), 1);
}

#[test]
fn small_things_written_the_natural_way_are_taken() {
    // A bare diameter, a slot taller than wide, corners round a point, an opening without its
    // depth, one item of a list.
    let m = built("let cols = [[0, 5], [20, 8]]\npart a material PLA {\n  plate = box(60, 60, h: 5)\n  h = cut hole(6) on plate.top at {x: cols[2][1], y: 0} through\n  slots = cut slot(4.5, 11) on plate.top at corners(30, 30, center: {x: 5, y: 0}) through\n  wall = add box(x: 60, y: 4, z: 30) at {x: 0, y: 28, z: 2.5}\n  win = cut box(x: 12, z: 8) on wall.side(+y) through wall\n}\n");
    let ext = |n: &str| m.parts[0].features.iter().find(|f| f.name == n).unwrap().extent.unwrap();
    let (lo, hi) = ext("h");
    assert!((lo.x - 17.0).abs() < 1e-6 && (hi.x - 23.0).abs() < 1e-6, "{lo:?} {hi:?}");
    let (lo, hi) = ext("slots");
    assert!((hi.y - lo.y - 41.0).abs() < 1e-6 && (lo.x + 12.25).abs() < 1e-6 && (hi.x - 22.25).abs() < 1e-6, "{lo:?} {hi:?}");
    let (lo, hi) = ext("win");
    assert!((hi.x - lo.x - 12.0).abs() < 1e-6 && (hi.z - lo.z - 8.0).abs() < 1e-6, "{lo:?} {hi:?}");
}

#[test]
fn outline_points_go_straight_into_revolve_and_for_among_them() {
    let m = built("part a material PLA { b = revolve([0, 0], [10, 0], [10, 20], [0, 20]) }\npart c material PLA { b = polygon([0, 0], for i in 1..3: [i * 10, 5 * i], [0, 15], h: 2) at {x: 40, y: 0, z: 0} }\n");
    assert!((volume(&m, 0) / (std::f64::consts::PI * 2000.0) - 1.0).abs() < 1e-6, "{}", volume(&m, 0));
    assert!((volume(&m, 1) - 450.0).abs() < 1e-6, "{}", volume(&m, 1));
}

#[test]
fn a_wall_behind_a_bracket_takes_push_but_not_pull() {
    let bracket = |held: &str| format!("part b material PETG {{\n  plate = box(40, 10, h: 120) at {{x: 0, y: 5, z: 0}}\n  arm = add box(40, 60, h: 10) at {{x: 0, y: 38, z: 20}}\n  screw = cut hole(d: 6) on plate.side(+y) at [{{x: 0, z: 105}}] through\n}}\n{held}\nload 40 N at {{x: 0, y: 65, z: 30}} on b toward -z\ncheck deflection(b) <= 50 mm\n");
    let sag = |held: &str| {
        let m = built(&bracket(held));
        let d = detail(&m, "deflection");
        d.split(" is ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let _turn = ploceus_eval::sim::fea::test_turn();
    // The screw alone lets the plate swing; the wall stops that; glued all over it is stiffest.
    let (screw, wall, glued) = (sag("fixed b.screw"), sag("fixed b.screw\nrests b.plate.side(-y)"), sag("fixed b.screw, b.plate.side(-y)"));
    assert!(screw > 1.5 * wall && wall > glued, "{screw} {wall} {glued}");
    // Nothing but a wall holds nothing.
    let m = evaluate(&bracket("rests b.plate.side(-y)"));
    assert!(m.diags.iter().any(|d| d.code == "W0640"), "{:?}", m.diags);
}

#[test]
fn water_stands_under_a_shoulder_as_well() {
    // A bottle: wide below, a narrow neck. All of its inside holds water.
    let m = built("part b material PLA {\n  outer = revolve([0, 0], [32, 0], [32, 60], [12, 80], [12, 90], [0, 90])\n  inner = cut revolve([0, 2], [30, 2], [30, 59], [10, 79], [10, 95], [0, 95]) at {x: 0, y: 0, z: 0}\n}\ncheck water_held(b) >= 190 ml\ncheck water_held(b) <= 205 ml\ncheck water_left(b) >= 190 ml\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
}

#[test]
#[ignore = "nightly: a quarter of an hour: a thin can, solved to a proven buckling factor"]
fn a_thin_wall_pushed_on_is_not_passed_by_the_whole_cans_section() {
    // As one tube it stands 138 times the push; the 2 mm wall it is pushed on does not.
    let m = built("part vase material PETG {\n  body = cylinder(d: 100, h: 120)\n  bore = cut pocket(inset: 2, depth: 118) on body.top\n}\nfixed vase.body.bottom\nload 30 N at {x: 50, y: 0, z: 110} toward -x\ncheck safety_factor(vase) >= 2\n");
    // (By its stress alone 5.5 times. The wall buckles at 20 times the push, and gives more on the way there.)
    let c = &m.checks[0];
    let factor: f64 = c.detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    assert!(c.pass == Some(true) && (3.9..5.0).contains(&factor), "{}", c.detail);
}

#[test]
fn a_soft_part_is_squeezed_without_a_warning() {
    let pump = |soft: &str| format!("part tube reference{soft} {{\n  t = cylinder(d: 8, h: 60) at {{x: 0, y: 0, z: 10}} along +x\n}}\npart roller material PLA {{\n  r = cylinder(d: 20, h: 12) at {{x: 30, y: -6, z: 22}} along +y\n}}\nassembly {{\n  roller slide +x range [-20, 20]\n}}\n");
    assert!(built(&pump("")).diags.iter().any(|d| d.code == "W0520"));
    let m = built(&pump(" soft"));
    assert!(!m.diags.iter().any(|d| matches!(d.code, "W0520" | "W0570")), "{:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.code == "N0593" && n.contains("`tube` is soft")), "{:?}", m.notes);
}

#[test]
fn a_stretch_of_a_face_is_held_or_pushed_on() {
    let bar = |held: &str| format!("part bar material PETG {{\n  b = cylinder(d: 20, h: 120) at {{x: 0, y: 0, z: 0}} along +x\n}}\n{held}\nload 20 N on bar.b.end within x 110..120 toward -z\ncheck deflection(bar) <= 50 mm\n").replace("bar.b.end", "bar.b.side");
    let sag = |held: &str| {
        let m = built(&bar(held));
        let d = detail(&m, "deflection").to_string();
        d.split(" is ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let _turn = ploceus_eval::sim::fea::test_turn();
    let (long, short) = (sag("fixed bar.b.side within x 0..20"), sag("fixed bar.b.side within x 0..70"));
    // Free lengths of about 95 and 45 mm: about their cubes apart.
    assert!((6.0..11.0).contains(&(long / short)), "{long} {short}");
    // F L^3 / 3 E I with the free length.
    let m = built(&bar("fixed bar.b.side within {x: 0..20}"));
    let s = &m.loads[0].supports[0].faces;
    assert!((s.area - std::f64::consts::PI * 20.0 * 20.0).abs() < 1.0 && (s.centroid.x - 10.0).abs() < 0.01, "{} {:?}", s.area, s.centroid);
    // Off the end, and at a point.
    assert!(evaluate(&bar("fixed bar.b.side within x 130..150")).diags.iter().any(|d| d.code == "E0641" && d.message.contains("nothing of")));
    let m = evaluate("part bar material PLA {\n  b = box(20, 20, h: 20)\n}\nfixed bar.b.bottom\nload 5 N at {x: 0, y: 0, z: 14} within x 0..2 toward -z\n");
    assert!(m.diags.iter().any(|d| d.message.contains("inside `bar`, 6 mm under")), "{:?}", m.diags);
}

#[test]
fn a_stroke_is_as_wide_as_said_all_along() {
    // Straight, square bends, round bends and round ends: area = length of the middle × width.
    let m = built("part a material PLA { b = stroke([0, 0], [50, 0], w: 6, h: 10) }\npart c material PLA { b = stroke([0, 0], [40, 0], [40, 30], w: 4, r: 10, h: 10) at {y: 60} }\npart d material PLA { b = stroke([0, 0], [30, 0], [30, 24], [0, 24], w: 6, r: 12, h: 10, round: true) at {y: 120} }\npart e material PLA { b = stroke([0, 0], tip: [30, 0], [30, 25], w: 4, h: 20) at {x: 100}\n  holes = cut hole(3) on b.side(end) at row(2, 8, along: z) through }\npart f material PLA { b = stroke([0, 0], spline([10, 6], [20, -6], [30, 6]), [40, 0], w: 3, h: 10) at {x: 100, y: 60} }\n");
    let pi = std::f64::consts::PI;
    let near = |k: usize, want: f64| assert!((volume(&m, k) / want - 1.0).abs() < 1e-4, "{k}: {} not {want}", volume(&m, k));
    near(0, 3000.0);
    near(1, (30.0 + 20.0 + pi * 5.0) * 40.0);
    // A U: two legs of 18, a half circle of radius 12, and half a disc round each end point.
    near(2, ((36.0 + pi * 12.0) * 6.0 + pi * 9.0) * 10.0);
    assert!(m.parts[3].features[1].summary.contains("x2"), "{}", m.parts[3].features[1].summary);
    // Bends too big for the line, and a line back over itself: said, with what to do.
    for bad in ["stroke([0, 0], [10, 0], [10, 10], w: 4, r: 12, h: 5)", "stroke([0, 0], [30, 0], [0, 0.5], w: 4, h: 5)", "stroke([0, 0], w: 4, h: 5)"] {
        let m = evaluate(&format!("part a material PLA {{ b = {bad} }}\n"));
        assert_eq!(m.errors(), 1, "{bad}: {:?}", m.diags);
        assert!(m.diags[0].fix.is_some());
    }
}

#[test]
fn for_goes_through_a_list() {
    let m = built("let days = [\"M\", \"T\"]\nlet pts = [[-20, 0], [0, 10], [20, -5]]\npart base material PLA {\n  plate = box(60, 40, 5)\n  pins = add cylinder(d: 5, h: 8) on plate.top at [for p in pts: {x: p[1], y: p[2]}]\n}\nfor i, d in days {\n  part tile[i] material PLA {\n    body = box(28, 18, 4) at {x: i * 35, y: -60}\n    name = cut text(\"{d}{i}\", size: 10, depth: 0.8) on body.top\n    own = cut text(d, size: 10, depth: 0.8) on body.bottom\n  }\n}\nfor w in [4, 8] { part bar[w] material PLA { body = box(w, 30, 4) at {x: w * 5, y: 60} } }\nfor s in [-1, 1] { check inside({x: s * 29, y: 0, z: 2}, base) }\n");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["base", "tile1", "tile2", "bar4", "bar8"]);
    assert!(m.parts[0].features[1].summary.contains("x3"), "{}", m.parts[0].features[1].summary);
    assert!(m.parts[2].features[1].summary.contains("\"T2\""), "{}", m.parts[2].features[1].summary);
    assert_eq!(evaluate("for p in 5 { part a material PLA { b = box(1, 1, 1) } }\n").errors(), 1);
}

#[test]
fn a_value_can_be_named_in_the_part_that_uses_it() {
    let m = built("part a material PLA {\n  let wall = 3\n  b = box(40, 40, 20)\n  in = cut box(40 - 2 * wall, 40 - 2 * wall, 20 - wall) on b.top\n}\n");
    assert!((volume(&m, 0) - (32000.0 - 34.0 * 34.0 * 17.0)).abs() < 1e-6);
}

#[test]
fn a_part_prints_on_a_face_of_its_own() {
    let src = |p: &str| format!("printer {{ material: PETG }}\npart arm {p} {{\n  tie = box(60, 20, 6) at {{x: 0, y: 0, z: 20}} tilt 20 toward +x\n  peg = add cylinder(d: 8, h: 10) on tie.top\n}}\n");
    let m = built(&src("print: tie.bottom"));
    let p = &m.prints[0];
    assert!(p.analysis.issues.is_empty() && (p.analysis.contact - 1200.0).abs() < 1.0, "{:?}", p.analysis);
    assert!((p.rot().det() - 1.0).abs() < 1e-9);
    assert!(m.notes.iter().any(|n| n.text.contains("lies on its tie.bottom side")) && !m.notes.iter().any(|n| n.text.contains("tie.bottom[")), "{:?}", m.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
    // As modelled it leans: said, with the face to lie it on.
    let m = evaluate(&src(""));
    let d = m.diags.iter().find(|d| d.code == "W0751").expect("leans");
    assert!(d.fix.as_deref().unwrap().contains("print: tie.bottom"), "{:?}", d.fix);
    assert_eq!(evaluate(&src("print: tie.botom")).errors(), 1);
    assert_eq!(built(&src("flipped")).prints[0].side, "+z");
}

#[test]
fn nothing_stands_on_a_table_when_it_is_mounted() {
    let src = |top: &str| format!("{top}part dev reference {{\n  body = box(30, 20, 10) at {{z: 12}}\n  usb = cut port(9, 3.2) on body.bottom\n}}\npart hood material PLA {{ body = tube(od: 60, id: 54, h: 30) at {{z: 0}} }}\n");
    assert!(evaluate(&src("")).diags.iter().any(|d| d.code == "W0545" && d.message.contains("the table")));
    let m = built(&src("mounted on pole\n"));
    assert!(m.diags.is_empty(), "{:?}", m.diags);
}

#[test]
fn small_shoulders_and_shallow_slopes_print() {
    let m = built("printer { material: PETG }\npart roll {\n  body = cylinder(d: 20, h: 30)\n  step = add cylinder(d: 23, h: 10) on body.top\n}\npart ball { body = cylinder(d: 20, h: 12) at {x: 40}\n  soft_foot = fillet body.bottom.edges 0.6 }\n");
    assert!(!m.diags.iter().any(|d| d.code == "W0751"), "{:?}", m.diags);
    let m = evaluate("printer { material: PETG }\npart roll {\n  body = cylinder(d: 20, h: 30)\n  step = add cylinder(d: 28, h: 10) on body.top\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "W0751"));
}

#[test]
fn a_bolt_sunk_in_a_pocket_is_measured_from_its_seat() {
    // 30 mm between the head's seat and the nut's far face; the face is 5 mm higher.
    let src = |l: u32| format!("part b material PLA {{\n  body = box(40, 40, 40)\n  hole1 = cut hole(M6 clearance) on body.top through\n  sunk = cut hex(M6 nut, depth: 5) on body.top\n  trap = cut hex(M6 nut, depth: 6) on body.bottom\n}}\nhardware M6x{l} hex head screw x1 at b.hole1 nut: b.trap\n");
    assert!(!evaluate(&src(40)).diags.iter().any(|d| d.code == "W0685"), "{:?}", evaluate(&src(40)).diags);
    assert!(evaluate(&src(30)).diags.iter().any(|d| d.code == "W0685"));
}

/// `cut fit(board.jack)`: room for the plug that goes into a `port`, as the plug check wants it;
/// the check that fails without it says how much and gives the line.
#[test]
fn a_plug_gets_its_room_from_the_port() {
    let src = |line: &str| format!("printer {{ material: PETG }}\npart board reference {{\n  pcb = box(50, 26, h: 1.6) at {{x: 0, y: 0, z: 3}}\n  usb = add box(9, 7, h: 3.4) on pcb.top at {{x: 0, y: -9.5}}\n  jack = cut port(8.4, 2.6, depth: 5) on usb.side(-y)\n}}\npart case {{\n  body = box(60, 36, h: 20)\n  room = cut box(52, 28, h: 17) on body.top\n{line}}}\ncheck plugs_in(board.jack)\n");
    let m = evaluate(&src(""));
    assert_eq!(m.checks[0].pass, Some(false));
    assert!(m.checks[0].detail.contains("x -7.2..7.2, z 2..10.6"), "{}", m.checks[0].detail);
    let w = m.diags.iter().find(|d| d.code == "W0545").expect("W0545");
    let fix = w.fix.as_deref().unwrap();
    assert!(fix.contains("in `case`: `plug_room = cut fit(board.jack)`"), "{fix}");
    let m = evaluate(&src("  plug_room = cut fit(board.jack)\n"));
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    assert!(m.diags.is_empty(), "{:?}", m.diags);
    let m = evaluate(&src("  plug_room = cut fit(board.usb)\n"));
    assert!(m.diags.iter().any(|d| d.code == "E0328" && d.message.contains("not a `port`")), "{:?}", m.diags);
}

/// Values have no order: a `let` may use one written below it, also below the part that uses it.
#[test]
fn values_are_read_in_any_order() {
    let m = built("let w = 2 * half + edge\nparam half = 10\nlet edge = half / 5\npart a material PLA { b = box(w, floor_t * 4, h: 6) }\nlet floor_t = 3\n");
    let (lo, hi) = m.parts[0].body.as_ref().unwrap().bounds().unwrap();
    assert!((hi - lo - ploceus_geom::v3(22.0, 12.0, 6.0)).length() < 1e-9);
    let m = evaluate("let a = b + 1\nlet b = a + 1\npart p material PLA { x = box(a, 4, h: 6) }\n");
    assert!(m.errors() > 0);
}

/// Text on its face: as large as fits, in lines, and a warning when it runs off.
#[test]
fn text_keeps_to_its_face() {
    let src = |t: &str| format!("part tag material PLA {{\n  body = box(60, 30, h: 4)\n  t = cut text({t}, depth: 0.6, bold: true) on body.top\n}}\n");
    let wide = |m: &Model| m.parts[0].features[1].extent.map(|(lo, hi)| (hi.x - lo.x, hi.y - lo.y)).unwrap();
    let m = built(&src("\"MARTA'S BAG\", fit: 50"));
    assert!((49.0..=50.0).contains(&wide(&m).0), "{:?}", wide(&m));
    let one = wide(&built(&src("\"MARTA\", size: 7"))).1;
    let m = built(&src("\"MARTA\\nBAG\", size: 7"));
    assert!((wide(&m).1 - one - 1.6 * 7.0).abs() < 0.3, "{:?} {one}", wide(&m));
    let m = evaluate(&src("\"MARTA'S BAG\", size: 9"));
    let w = m.diags.iter().find(|d| d.code == "W0603").expect("W0603");
    assert!(w.fix.as_deref().unwrap().contains("size: 6"), "{w:?}");
}

/// A pin's hole that breaks out along the side of its part is said; one that opens into an
/// earlier cut (a keyhole) is meant.
#[test]
fn a_hole_open_along_its_side_is_said() {
    let codes = |src: &str| evaluate(src).diags.iter().map(|d| d.code).collect::<Vec<_>>();
    assert!(codes("part link material PLA {\n  body = box(16, 14, h: 6)\n  a = cut hole(d: 5) on body.top at {x: 8} through\n}\n").contains(&"W0537"));
    assert!(!codes("part link material PLA {\n  body = box(16, 14, h: 6)\n  a = cut hole(d: 5) on body.top at {x: 4} through\n}\n").contains(&"W0537"));
    assert!(!codes("part key material PLA {\n  body = box(30, 14, h: 6)\n  s = cut slot(12, 4, h: 8) at {z: -1}\n  big = cut hole(d: 7) on body.top at {x: 5} through\n}\n").contains(&"W0537"));
    // A line with round ends reaches round the pins at its end points.
    let m = built("part link material PLA {\n  body = stroke([0, 0], [20, 0], w: 12, h: 6, round: true)\n  a = cut hole(d: 5) on body.top at {x: 0, y: 0}, {x: 20, y: 0} through\n}\n");
    assert!(!m.diags.iter().any(|d| d.code == "W0537"), "{:?}", m.diags);
}

/// `load 1.2 mm …` pushes a part that far and says the force it takes; `rests` alone holds what
/// the loads press down, and says when they tip it over.
#[test]
fn pushed_a_distance_and_standing_on_its_feet() {
    let bar = |load: &str, held: &str, check: &str| format!("part bar material PLA {{\n  b = box(80, 10, h: 4)\n}}\n{held}\n{load}\ncheck {check}\n");
    // A cantilever 80 long, 10 x 4: 3 E I d / L^3 with PLA's own E, against the force it says.
    let m = evaluate(&bar("load 2 mm on bar.b.side(+x) toward -z", "fixed bar.b.side(-x)", "safety_factor(bar) >= 1"));
    let f = m.loads[0].loads[0].magnitude;
    let m2 = evaluate(&bar(&format!("load {f} N on bar.b.side(+x) toward -z"), "fixed bar.b.side(-x)", "deflection(bar, at: bar.b.side(+x)) <= 1 mm"));
    let d: f64 = m2.checks[0].detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).expect("a deflection");
    assert!((d - 2.0).abs() < 0.12, "{d} {}", m2.checks[0].detail);
    let stand = "part stool material PLA {\n  top = box(60, 40, h: 5) at {z: 20}\n  legs = add box(6, 40, h: 20.5) at [{x: -20, z: 0}, {x: 20, z: 0}]\n}\nrests stool.legs.bottom\n";
    let m = evaluate(&format!("{stand}load 100 N on stool.top.top toward -z\ncheck safety_factor(stool) >= 2\n"));
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    let m = evaluate(&format!("{stand}load 100 N at {{x: 29, y: 0, z: 25}} toward -z\ncheck safety_factor(stool) >= 2\n"));
    assert!(m.checks[0].pass.is_none() && m.checks[0].detail.contains("tips over"), "{}", m.checks[0].detail);
}

/// A range is in degrees however its ends are written: `90`, `90 deg`, or worked out from an
/// angle. (`90 deg` was once read as 1.57.)
#[test]
fn a_range_written_in_degrees_is_in_degrees() {
    let of = |r: &str, how: &str| {
        let m = evaluate(&format!("param rest = 12\nlet swing = asin(0.5) + rest\npart a material PLA {{ b = box(20, 6, h: 5) }}\nassembly {{ a {how} range {r} }}\n"));
        m.joints.first().map(|j| j.range).ok_or_else(|| m.diags.iter().map(|d| d.code).collect::<Vec<_>>())
    };
    assert_eq!(of("[0, 90]", "hinge +z"), Ok((0.0, 90.0)));
    assert_eq!(of("[-90 deg, 90 deg]", "hinge +z"), Ok((-90.0, 90.0)));
    assert_eq!(of("[0, swing * 36]", "hinge +z"), Ok((0.0, 1512.0)));
    assert_eq!(of("[0, swing / 1 deg * 36]", "hinge +z").map(|r| (r.1 - 1512.0).abs() < 1e-6), Ok(true));
    assert_eq!(of("[0, 25 mm]", "slide +z"), Ok((0.0, 25.0)));
    assert!(of("[0, 25 deg]", "slide +z").is_err_and(|c| c.contains(&"E0574")));
    assert!(of("[0, 25 mm]", "hinge +z").is_err_and(|c| c.contains(&"E0574")));
    // A pose is given as values too.
    let m = evaluate("part base material PLA { b = box(60, 60, h: 4) at {x: 0, y: 0, z: -6} }\npart a material PLA { b = box(40, 6, h: 5) at {x: 20, y: 0, z: 0} }\nassembly { a hinge +z at {x: 0, y: 0} range [0, 90] }\ncheck width(a, pose: {a: 90 deg}) <= 6.01\ncheck width(a, pose: {a: max}) <= 6.01\ncheck width(a, pose: \"a=0\") >= 39.9\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
}

/// `ellipsoid(w, d, h)` is exact to the fit, turns with `spin`, and joins to another with a fillet
/// wherever it sits; so do balls.
#[test]
fn ellipsoids_and_balls_join_with_a_fillet() {
    let pi = std::f64::consts::PI;
    let m = built("part a material PLA { b = ellipsoid(80, 60, h: 40) }\npart c material PLA { b = ellipsoid(40, 12, h: 8) at {x: 90, y: 0, z: 10} spin 30 }\n");
    assert!((volume(&m, 0) / (pi / 6.0 * 80.0 * 60.0 * 40.0) - 1.0).abs() < 1e-6);
    assert!((volume(&m, 1) / (pi / 6.0 * 40.0 * 12.0 * 8.0) - 1.0).abs() < 1e-6);
    let (lo, hi) = m.parts[0].body.as_ref().unwrap().bounds().unwrap();
    assert!((lo - ploceus_geom::v3(-40.0, -30.0, 0.0)).length() < 1e-4 && (hi - ploceus_geom::v3(40.0, 30.0, 40.0)).length() < 1e-4, "{lo:?} {hi:?}");
    // Off to one side, where the ball rolls across seams that lean away from the join.
    for (shell, head) in [
        ("sphere(d: 70)", "sphere(d: 22) at {x: 40, y: 0, z: 10}"),
        ("ellipsoid(90, 70, h: 56)", "ellipsoid(26, 22, h: 20) at {x: 52, y: 0, z: 10}"),
        ("ellipsoid(90, 70, h: 56)", "ellipsoid(27.2, 17.1, h: 17) at {x: 23.34, y: 20.43, z: 19.65}"),
    ] {
        let m = built(&format!("part t material PLA {{\n  shell = {shell} at {{x: 0, y: 0, z: 0}}\n  head = add {head}\n  neck = fillet edges(shell, head) 3\n}}\n"));
        assert_eq!(m.errors(), 0, "{head}: {:?}", m.diags);
    }
}

/// Inch screws have their holes too; two loops go in one list; a value that is not there is said.
#[test]
fn inch_holes_and_two_loops_in_a_list() {
    let m = built("part a material PLA { b = box(60, 60, h: 4)\n  h = cut hole(1/4-20 clearance) on b.top at [for i in 0..2, j in 0..1: {x: i * 15 - 15, y: j * 15 - 7}] through\n}\n");
    let r = 6.76f64 / 2.0;
    assert!((volume(&m, 0) - (60.0 * 60.0 * 4.0 - 6.0 * std::f64::consts::PI * r * r * 4.0)).abs() < 1.0, "{}", volume(&m, 0));
}

/// A strength check without the small details: solved as if their lines were not written.
#[test]
fn a_strength_check_leaves_details_out() {
    let src = |x: &str| format!("printer {{ infill: 100 }}\npart arm material PLA {{\n  b = box(100, 20, h: 8)\n  t = cut text(\"LOAD\", size: 8, depth: 0.6, bold: true) on b.top\n  k = fillet t.floor.edges 0.1\n}}\nfixed arm.b.side(-x)\nload 20 N on arm.b.side(+x) toward -z\ncheck safety_factor(arm{x}) >= 2\n");
    let c = evaluate(&src(", ignore: t")).checks.remove(0);
    // 6 F L / (b h^2) = 9.375 MPa at the root, and a little more at the held edge itself.
    let peak: f64 = c.detail.split("peak ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    assert!(c.pass == Some(true) && (9.375..=9.375 * 1.15).contains(&peak) && c.detail.contains("solved without `t`, and what is made on them, `k`"), "{}", c.detail);
    for x in ["b", "nope"] {
        assert_eq!(evaluate(&src(&format!(", ignore: {x}"))).checks[0].pass, None);
    }
}

/// A cam fixed to a shaft pushes with its own outline.
#[test]
fn a_cam_on_a_shaft_lifts_by_its_own_throw() {
    let m = evaluate("part shaft material PLA { rod = cylinder(d: 8, h: 40) at {x: 0, y: -20, z: 0} along +y }\npart lifter material PLA { disc = cylinder(r: 13, h: 8) at {x: 0, y: -4, z: -6} along +y\n  bore = cut hole(d: 8) on disc.top at {x: 0, z: 0} through }\npart duck material PLA { stem = box(10, 6, h: 30) at {x: 0, y: 0, z: 7} }\nassembly {\n  shaft hinge +y continuous\n  lifter with shaft\n  duck slide +z cam lifter\n}\n");
    assert!(m.diags.is_empty(), "{:?}", m.diags);
    let duck = m.joints.iter().find(|j| j.part == "duck").unwrap();
    let most = duck.cam.as_ref().unwrap().iter().map(|p| p.1).fold(0.0, f64::max);
    assert!((most - 12.0).abs() < 0.01, "{most}");
}

/// What an outline cuts, laid along any direction and turned, is what it adds there.
#[test]
fn a_turned_outline_cuts_where_it_adds() {
    for shape in ["polygon([10, 10], [30, 10], [30, 15], h: 80)", "box(20, 4, h: 80)"] {
        for how in ["+x", "-x", "+y", "-y", "+z", "-z"] {
            for turn in ["", " spin 30", " spin 200"] {
                let m = built(&format!("part a material PLA {{\n  body = box(100, 100, h: 100) at {{z: -50}}\n  c = cut {shape} along {how}{turn}\n}}\npart b material PLA {{ body = {shape} along {how}{turn} }}\n"));
                let (cut, added) = (m.parts[0].body.as_ref().unwrap(), m.parts[1].body.as_ref().unwrap());
                // (Nothing in common is an error of its own.)
                let both = ploceus_kernel::boolean(cut, added, ploceus_kernel::BoolOp::Intersect).map_or(0.0, |b| ploceus_kernel::mass::mass_props(&b).volume);
                assert!(both.abs() < 1e-3, "{shape} along {how}{turn}: {both} mm3 of it left uncut");
            }
        }
    }
}

/// An outline laid along -z is read as it is seen from above: x stays x and y stays y.
#[test]
fn an_outline_along_down_is_not_mirrored() {
    let m = built("part a material PLA { body = polygon([10, 10], [30, 10], [30, 15], h: 8) along -z }\n");
    let c = ploceus_kernel::mass::mass_props(m.parts[0].body.as_ref().unwrap()).centroid;
    assert!((c.x - 70.0 / 3.0).abs() < 1e-6 && (c.y - 35.0 / 3.0).abs() < 1e-6, "{c:?}");
}

/// A `let` in a part, or in a `for` round lines, is that part's or pass's own.
#[test]
fn a_let_belongs_to_its_part_and_its_pass() {
    let m = built("part p material PLA {\n  let a = 10\n  b = box(a, a, h: a)\n}\npart q material PLA {\n  let a = 20\n  b = box(a, a, h: a) at {x: 40}\n}\nfor i in 1..3 {\n  let w = [46, 22, 36][i]\n  part r[i] material PLA { b = box(w, 5, h: 5) at {y: 30 * i, z: (i % 2) * 10} }\n  check width(r[i]) == w\n}\ncheck height(q) == 20\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
    // The marks that keep them apart are never shown.
    let text = m.checks.iter().map(|c| format!("{}{}", c.text, c.detail)).chain(m.parts.iter().flat_map(|p| p.features.iter().map(|f| f.summary.clone()))).collect::<String>();
    assert!(!text.contains('ˑ'), "{text}");
    // Two parts have one of that name: which is meant is asked.
    let m = evaluate("part p material PLA {\n  let a = 10\n  b = box(a, a, h: a)\n}\npart q material PLA {\n  let a = 20\n  b = box(a, a, h: a) at {x: 40}\n}\ncheck height(q) == a\n");
    let d = m.diags.iter().find(|d| d.code == "E0206").unwrap();
    let fix = d.fix.as_deref().unwrap_or_default();
    assert!(d.message == "unknown name `a`" && fix.contains("`p` and `q` alone"), "{} {fix}", d.message);
}

/// `side(+z)` is the flat face that looks that way, a face flush with a neighbour's is still
/// loaded by its own name, and `ignore` takes the part's features by theirs.
#[test]
fn faces_and_features_by_their_plain_names() {
    built("part b material PLA {\n  f = box(20, 20, h: 5)\n  t = add box(4, 4, h: 5) on f.side(+z)\n}\ncheck height(b) == 10\n");
    let m = built("part rail material PETG {\n  plate = box(80, 10, h: 60)\n  shelf = add box(80, 40, h: 5) at {y: -20, z: 55}\n}\nfixed rail.plate.side(+y)\nload 20 N on rail.shelf.top toward -z\ncheck safety_factor(rail) >= 2\n");
    let load = &m.loads[0].loads[0];
    let within = &load.faces.as_ref().unwrap().stretches[0].within;
    assert!(!within.axes.is_empty(), "the load goes on the shelf's stretch of the top alone");
    assert_eq!(m.checks[0].pass, Some(true), "{}", m.checks[0].detail);
    let m = built("part body material PETG {\n  plate = box(60, 40, h: 6)\n  taps = cut hole(d: 3) through on plate.top at {x: 10, y: 0}\n}\nfixed body.plate.side(+x)\nload 20 N on body.plate.side(-x) toward -z\ncheck safety_factor(body, ignore: [taps]) >= 2\n");
    assert!(m.checks[0].detail.contains("solved without `taps`"), "{}", m.checks[0].detail);
}

/// Letters a tenth of a millimetre fine do not keep a part from being solved.
#[test]
#[ignore = "nightly: a quarter of an hour, on over half a million elements"]
fn fine_details_do_not_keep_a_part_from_being_solved() {
    let c = evaluate("part arm material PLA {\n  b = box(150, 60, h: 6)\n  h = cut hole(d: 5) through on b.top at row(2, 50, along: y, center: {x: -69, y: 0})\n  t = cut text(\"LOAD LIMIT\", size: 7, depth: 0.4, bold: true) on b.top at {x: 5, y: 12}\n  k = fillet t.floor.edges 0.1\n  t2 = cut text(\"LOAD LIMIT\", size: 7, depth: 0.4, bold: true) on b.top at {x: 5, y: 0}\n  k2 = fillet t2.floor.edges 0.1\n  t3 = cut text(\"LOAD LIMIT\", size: 7, depth: 0.4, bold: true) on b.top at {x: 5, y: -12}\n  k3 = fillet t3.floor.edges 0.1\n}\nfixed arm.h\nload 20 N on arm.b.side(+x) toward -z\ncheck safety_factor(arm) >= 2\n").checks.remove(0);
    // 6 F L / (b h^2) across what the two holes leave is 9.6 MPa, and three times that beside a hole
    // held rigid: it does not keep a factor of 2, letters or no letters.
    let peak: f64 = c.detail.split("peak ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    // (And 6 mm of board does not buckle, whatever a few flat elements by the letters do.)
    assert!(c.pass == Some(false) && (25.0..45.0).contains(&peak) && !c.detail.contains("buckles"), "{}", c.detail);
}

/// An accepted click does not hide running into something else.
#[test]
fn one_reason_does_not_accept_two_collisions() {
    let src = |x: &str| format!("part slider material PLA {{ b = box(10, 10, h: 10) at {{z: 1}} }}\npart bump material PLA {{ b = box(2, 10, h: 3) at {{x: 15, y: 0, z: 9.5}} }}\npart post material PLA {{ b = box(4, 4, h: 8) at {{x: 30, y: 0, z: 2}} }}\nassembly {{ slider slide +x range [0, 40] }}\naccept W0570 slider \"{x}\"\n");
    let codes = |s: &str| evaluate(s).diags.iter().map(|d| d.code.to_string()).collect::<Vec<_>>();
    assert_eq!(codes(&src("clicks over the bump")), ["W0570", "W0593"]);
    assert_eq!(codes(&src("clicks over the bump and pushes the post")), [""; 0]);
    let m = evaluate(&src("clicks over the bump"));
    assert!(m.diags[1].message.contains("`bump` and `post`"), "{}", m.diags[1].message);
}

/// A face that only pushes back: the part comes away from it where it is pulled off.
#[test]
fn a_plate_on_a_wall_lifts_off_where_it_is_pulled() {
    let src = |x: &str| format!("part p material PETG {{\n  b = box(40, 6, h: 80)\n  h = cut hole(d: 5) through on b.side(-y) at {{x: 0, z: 20}}\n  arm = add box(12, 30, h: 6) at {{y: -18, z: 5}}\n}}\nfixed p.h\n{x}load 20 N on p.arm.top toward -z\ncheck deflection(p) <= 5 mm\n");
    let value = |x: &str| {
        let c = evaluate(&src(x)).checks.remove(0);
        assert_eq!(c.pass, Some(true), "{}", c.detail);
        c.detail.split(" is ").nth(1).unwrap().split(' ').next().unwrap().parse::<f64>().unwrap()
    };
    // The wall takes the lower edge's push, so it bends less than hung on the screw alone.
    assert!(value("rests p.b.side(+y)\n") < 0.8 * value(""));
}

/// The rim of a rigid clamp pulls no layers apart that the wall beside it does not.
#[test]
fn a_clamp_rim_is_no_layer_failure() {
    let c = evaluate("part p material PETG print: -z {\n  b = box(40, 40, h: 6)\n  h = cut hole(M4 countersunk) through on b.top at row(2, 24)\n}\nfixed p.h\nload 20 N on p.b.side(+y) toward +z\ncheck safety_factor(p) >= 2\n").checks.remove(0);
    assert_eq!(c.pass, Some(true), "{}", c.detail);
}

/// Points as plain numbers: x and y on a top, x and z on a front.
#[test]
fn points_can_be_plain_numbers() {
    let part = |top: &str, front: &str| format!("part a material PLA {{\n  b = box(60, 40, h: 20)\n  h = cut hole(d: 4, depth: 5) on b.top at {top}\n  g = cut hole(d: 4, depth: 5) on b.side(-y) at {front}\n}}\n");
    let (plain, named) = (built(&part("[[10, 5], [-20, 8]]", "[7, 12]")), built(&part("[{x: 10, y: 5}, {x: -20, y: 8}]", "{x: 7, z: 12}")));
    let mid = |m: &Model| ploceus_kernel::mass::mass_props(m.parts[0].body.as_ref().unwrap()).centroid;
    assert!((mid(&plain) - mid(&named)).length() < 1e-12 && plain.parts[0].features[1].summary.contains("x2"));
}

#[test]
fn corners_numbers_and_functions_the_way_other_languages_write_them() {
    let v = |points: &str| volume(&built(&format!("part a material PLA {{ p = polygon({points}, h: 5) }}\n")), 0);
    let want = v("[0, 0, 3], [30, 0], [30, 20], [0, 20]");
    for p in ["[0, 0, r: 3], [30, 0], [30, 20], [0, 20]", "[0, 0] r 3, [30, 0], [30, 20], [0, 20]", "[0, 0, radius: 3], [30, 0], [30, 20], [0, 20]"] {
        assert!((v(p) - want).abs() < 1e-9, "{p}");
    }
    assert!(want < 3000.0 - 1.0);
    let m = built("let a = .15\nlet n = ceil(7 / 2) + floor(7 / 2)\npart p material PLA { b = box(n * 1 mm, 10 + a, h: 1) }\n");
    assert!((volume(&m, 0) - 7.0 * 10.15).abs() < 1e-9, "{}", volume(&m, 0));
}

#[test]
fn a_for_can_be_one_line_after_a_colon() {
    let long = built("part p material PLA {\n  b = box(40, 20, h: 5)\n  for i in 1..3 {\n    rib[i] = add box(2, 20, h: 4) at {x: i * 10 - 20, y: 0} on b.top\n  }\n  hole = cut hole(d: 2, depth: 5) on b.side(-y)\n}\n");
    let short = built("part p material PLA {\n  b = box(40, 20, h: 5)\n  for i in 1..3: rib[i] = add box(2, 20, h: 4)\n    at {x: i * 10 - 20, y: 0} on b.top\n  hole = cut hole(d: 2, depth: 5) on b.side(-y)\n}\n");
    let names = |m: &Model| m.parts[0].features.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&long), names(&short));
    assert_eq!(volume(&long, 0), volume(&short, 0));
    let m = built("for i, w in [10, 20]: part s[i] material PLA { b = box(w, 10, h: 5) at {x: 40 * i, y: 0} }\nassembly { for i in 1..2: s[i] slide +x range [0, 5] }\n");
    assert_eq!((m.parts.len(), m.joints.len()), (2, 2));
}

#[test]
fn loads_line_up_and_point_as_people_write_them() {
    let bar = "part a material PLA { p = box(20, 60, h: 5) }\n";
    let m = built(&format!("{bar}loadcase both {{\n  fixed a.p.side(-y)\n  load 10 N on a.p.side(+y) toward -z\n    load 5 N on a.p.side(+y) toward +x\n}}\n"));
    assert_eq!((m.loads[0].loads.len(), m.loads[0].supports.len()), (2, 1));
    let m = built(&format!("{bar}fixed a.p.side(-y)\nload 10 N on a.p.side(+y) toward [0, 1, -1]\n"));
    let d = m.loads[0].loads[0].direction;
    assert!((d.y - 0.5f64.sqrt()).abs() < 1e-9 && (d.z + 0.5f64.sqrt()).abs() < 1e-9, "{d:?}");
    // Newtons or kilograms? A number without a unit is not guessed at; one with it after the name is.
    let with = |push: &str| evaluate(&format!("{bar}let push = 1.7\nfixed a.p.side(-y)\nload {push} on a.p.side(+y) toward -z\n"));
    let m = with("push");
    let d = m.diags.iter().find(|d| d.code == "E0640").expect("no unit");
    assert!(d.message.contains("`load push` has no unit") && d.fix.as_ref().is_some_and(|f| f.contains("load push N") && f.contains("load push kg")), "{d:?}");
    let m = with("push N");
    assert!(m.errors() == 0 && (m.loads[0].loads[0].magnitude - 1.7).abs() < 1e-12, "{:?}", m.diags);
}

#[test]
fn what_a_deflection_check_says_is_what_was_worked_out() {
    let bar = "part a material PLA { p = box(20, 60, h: 5) }\nfixed a.p.side(-y)\nload 10 N on a.p.side(+y) toward -z\n";
    // Off the part: no answer, where it used to pass with the most the part moves.
    let m = built(&format!("{bar}check deflection(a, at: {{x: 0, y: 90, z: 2}}) >= 0.5 mm\n"));
    assert_eq!(m.checks[0].pass, None, "{:?}", m.checks[0]);
    // A limit the figures round to.
    let is = |limit: &str| {
        let m = built(&format!("{bar}check deflection(a) <= {limit} mm\n"));
        (m.checks[0].pass, m.checks[0].detail.clone())
    };
    let text = is("9").1;
    let v: f64 = text.split(" is ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let (pass, said) = is(&format!("{v}"));
    // (No mesh is that sure: kept by less than it may be off by is no pass.)
    assert!(pass.is_none() && said.contains("not proven"), "{said}");
}

#[test]
fn ignoring_a_loops_features_takes_every_copy() {
    let src = "part a material PLA {\n  p = box(20, 60, h: 5)\n  for i in 1..3: bump[i] = add sphere(d: 6) at {x: 0, y: i * 10 - 20} on p.top\n}\nfixed a.p.side(-y)\nload 10 N on a.p.side(+y) toward -z\n";
    let m = built(&format!("{src}check safety_factor(a, ignore: [bump]) >= 2\ncheck safety_factor(a, ignore: [bump[2]]) >= 2\ncheck safety_factor(a, ignore: [lump]) >= 2\n"));
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks[0]);
    assert!(m.checks[2].pass.is_none() && m.checks[2].detail.contains("`bump1`"), "{:?}", m.checks[2]);
}

#[test]
fn a_slanted_cut_is_where_the_same_add_is() {
    // What is added on a slanted face and cut again leaves nothing, whichever way the face looks.
    for side in ["+x", "-x", "+y", "-y"] {
        let on = |how: &str| format!("  t{how} = {how} polygon([0, 0], [9, 0], [0, 4], h: 3) on b.side({side})\n");
        let block = "part a material PLA {\n  b = loft(rect(40, 30), rect(20, 16), h: 30)\n";
        let (added, cut) = (built(&format!("{block}{}}}\n", on("add"))), built(&format!("{block}{}}}\n", on("cut"))));
        let mid = |m: &Model, more: bool| {
            let whole = built(&format!("{block}}}\n"));
            let (a, b) = (ploceus_kernel::mass::mass_props(m.parts[0].body.as_ref().unwrap()), ploceus_kernel::mass::mass_props(whole.parts[0].body.as_ref().unwrap()));
            let dv = a.volume - b.volume;
            assert!(if more { dv > 1.0 } else { dv < -1.0 }, "{side}: {dv}");
            (a.centroid * a.volume - b.centroid * b.volume) * (1.0 / dv)
        };
        let (up, down) = (mid(&added, true), mid(&cut, false));
        // Both 1.5 mm from the face, on its two sides: 3 mm apart and no more.
        assert!(((up - down).length() - 3.0).abs() < 0.05, "{side}: {up:?} {down:?}");
    }
}

#[test]
fn a_screw_with_its_nut_is_said_once_and_drawn() {
    let src = "part base material PLA { b = box(30, 30, h: 10)\n  bore = cut hole(M4 clearance) on b.top through\n  trap = cut hex(M4 nut) on b.bottom }\npart lid material PLA { p = box(30, 30, h: 4) at {x: 0, y: 0, z: 10}\n  screw = cut hole(M4 clearance) on p.top through }\nhardware M4x16 socket x1 at lid.screw nut: base.trap\n";
    let m = built(src);
    let screws: Vec<&str> = m.notes.iter().filter(|n| n.code == "N0200").map(|n| n.text.as_str()).collect();
    assert!(screws.iter().all(|t| !t.contains("lid.screw")), "{screws:?}");
    let drawn = ploceus_eval::hardware::drawn(&m);
    assert_eq!(drawn.iter().map(|d| d.0.as_str()).collect::<Vec<_>>(), ["lid", "base"], "the screw and its nut");
    let (lo, hi) = drawn[1].1.bounds().unwrap();
    assert!(lo.z > -0.5 && hi.z < 4.5, "the nut in its pocket: {lo:?} {hi:?}");
}

#[test]
fn a_hook_of_blended_tubes_gets_its_strength() {
    // Rounds that run out to nothing left the stress mesh doubling for ever, and no answer.
    let m = built("part hook material PETG {\n  plate = box(x: 40, y: 8, z: 90) at {x: 0, y: 4, z: 0}\n  arm = add sweep(circle(d: 16), along: path([0, 4, 40], [0, -50, 40], [0, -50, 65], r: 14))\n  tip = add sphere(d: 16) at {x: 0, y: -50, z: 65}\n  soft = fillet edges(plate, arm) 5\n}\nfixed hook.plate.side(+y)\nload 60 N at {x: 0, y: -30, z: 48} toward -z\ncheck safety_factor(hook) >= 2\n");
    assert!(m.checks[0].pass.is_some(), "{:?}", m.checks[0]);
}

#[test]
fn a_named_outline_is_given_its_height_and_grown_for_its_pocket() {
    let key = "let key = polygon([0, 0], [30, 0], [30, 12], [0, 12])\n";
    let m = built(&format!("{key}part a material PLA {{ body = key(h: 5) }}\npart b material PLA {{ body = key(grow: 0.5, h: 5) at {{x: 50, y: 0, z: 0}} }}\npart c material PLA {{ body = polygon([0, 0], [30, 0], [30, 12], [0, 12], h: 5) at {{x: 100, y: 0, z: 0}} }}\n"));
    assert!((volume(&m, 0) - volume(&m, 2)).abs() < 1e-6);
    assert!((volume(&m, 1) - 31.0 * 13.0 * 5.0).abs() < 1e-6, "{}", volume(&m, 1));
    let m = evaluate(&format!("{key}part a material PLA {{ body = key(grow: -9, h: 5) }}\n"));
    assert!(m.diags.iter().any(|d| d.code == "E0321" && d.message.contains("cannot grow")), "{:?}", m.diags);
}

#[test]
fn ones_own_function_builds_what_its_shape_would() {
    let m = built("let peg(d, h: 6) = cylinder(d: d, h: h)\npart a material PLA { body = peg(4) }\npart b material PLA { body = peg(4, h: 12) at {x: 20, y: 0, z: 0} }\n");
    assert!((volume(&m, 0) * 2.0 - volume(&m, 1)).abs() < 1e-6 && volume(&m, 0) > 75.0);
}

#[test]
fn text_takes_values_in_braces() {
    let with = |words: &str| built(&format!("param gap = 0.3 in 0.1..1\nlet n = 4\npart a material PLA {{ body = box(80, 20, h: 5)\n  t = cut text(\"{words}\", size: 8, depth: 1) on body.top }}\n"));
    assert!((volume(&with("{gap} mm {n * 2}"), 0) - volume(&with("0.3 mm 8"), 0)).abs() < 1e-9);
    let m = evaluate("part a material PLA { body = box(80, 20, h: 5)\n  t = cut text(\"{gapp}\", size: 8, depth: 1) on body.top }\n");
    assert!(m.diags.iter().any(|d| d.message.contains("{gapp}")), "{:?}", m.diags);
}

#[test]
fn edges_takes_several_features_and_two_places_are_refused() {
    let part = |sel: &str| built(&format!("part a material PLA {{ body = box(60, 30, h: 6)\n  p = cut cylinder(d: 8, depth: 3) on body.top at {{x: -15, y: 0}}\n  q = cut cylinder(d: 8, depth: 3) on body.top at {{x: 15, y: 0}}\n  c = chamfer {sel} 0.5 }}\n"));
    let (a, b) = (part("edges(body.top, p, q)"), part("edges(body.top, [p, q])"));
    assert_eq!(volume(&a, 0), volume(&b, 0));
    assert!(volume(&a, 0) < volume(&part("edges(body.top, p)"), 0) - 1.0);
    let m = evaluate("part a material PLA { body = box(9, 9, h: 3) at {x: 1} at {x: 5} }\n");
    assert!(m.diags.iter().any(|d| d.code == "E0106"), "{:?}", m.diags);
}

#[test]
fn a_geneva_wheel_follows_its_crank_in_steps() {
    let geneva = |slot: f64| format!("let c = 40\nlet r = c * sin(45)\nlet at_pin(a) = -45 - atan2(r * sin(a), c - r * cos(a))\npart crank material PLA {{\n  disc = cylinder(d: 2 * r + 10, h: 4)\n  pin = add cylinder(d: 5, h: 8) at {{x: -r, y: 0, z: 4}}\n}}\npart wheel material PLA {{\n  disc = cylinder(d: 2 * r, h: 5) at {{x: c, y: 0, z: 5}}\n  for i in 0..3: slot[i] = cut stroke([5, 0], [30, 0], w: {slot}, h: 7, round: true) at {{x: c, y: 0, z: 4}} spin 45 + 90 * i\n}}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} continuous\n  wheel hinge +z at {{x: c, y: 0}} follows crank steps [for k in -9..9: [180 + 5 * k, at_pin(5 * k)]]\n}}\n");
    let m = built(&geneva(5.6));
    assert!(!m.diags.iter().any(|d| d.code == "W0570" || d.code == "W0711"), "{:?}", m.diags);
    let said: Vec<&str> = m.notes.iter().map(|n| n.text.as_str()).collect();
    assert!(said.iter().any(|t| t.contains("-90° on for each turn") && t.contains("ranges -90° to 0°")), "{said:?}");
    // It stands still until the pin is in, and the next turn goes on from there.
    let w = m.joints.iter().find(|j| j.part == "wheel").unwrap();
    for (crank, wheel) in [(0.0, 0.0), (100.0, 0.0), (180.0, -45.0), (300.0, -90.0), (540.0, -135.0), (-180.0, 45.0)] {
        assert!((w.follower_value(crank) - w.follower_value(0.0) - wheel).abs() < 1e-6, "{crank}: {}", w.follower_value(crank));
    }
    // A slot narrower than the pin is met.
    assert!(built(&geneva(4.6)).diags.iter().any(|d| d.code == "W0570"));
    let m = evaluate(&geneva(5.6).replace("180 + 5 * k", "180 - 5 * k"));
    assert!(m.diags.iter().any(|d| d.code == "E0575"), "{:?}", m.diags);
}

#[test]
fn copies_turn_about_a_point() {
    let at = |x: f64, axis: &str| built(&format!("part a material PLA {{ hub = cylinder(d: 20, h: 5) at {{x: {x}, y: 0, z: 0}}\n  arm = add box(20, 4, h: 5) at {{x: {}, y: 0, z: 0}} repeat 6 around {axis} }}\n", x + 15.0));
    let (home, off) = (at(0.0, "z"), at(40.0, "{x: 40, y: 0}"));
    assert!((volume(&home, 0) - volume(&off, 0)).abs() < 1e-6);
    let c = ploceus_kernel::mass::mass_props(off.parts[0].body.as_ref().unwrap()).centroid;
    assert!((c.x - 40.0).abs() < 1e-6 && c.y.abs() < 1e-6, "{c:?}");
}

fn said(m: &Model) -> String {
    m.notes.iter().map(|n| n.text.clone()).chain(m.diags.iter().map(|d| format!("{} {} {}", d.code, d.message, d.fix.clone().unwrap_or_default()))).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_catch_passed_just_before_the_end_of_the_range_is_seen() {
    // The arm is free at 85 degrees and at its end, 90, and passes a ridge between them.
    let arm = |ridge: &str| said(&built(&format!("part base material PLA {{\n  foot = box(20, 20, h: 5) at {{x: 0, y: 0, z: -20}}\n  post = add box(4, 4, h: 65) at {{x: 0, y: 0, z: -15}}\n{ridge}}}\npart arm material PLA {{ bar = box(x: 40, y: 2, z: 2) at {{x: 25, y: 0, z: 10}} }}\nassembly {{ arm hinge +z at {{x: 0, y: 0}} range [0, 90] }}\n")));
    let ridge = "  top = add box(4, 45, h: 4) at {x: 0, y: 20, z: 40}\n  drop = add cylinder(d: 1, h: 32) at {x: 40 * sin(2.5), y: 40 * cos(2.5), z: 9}\n";
    assert!(arm(ridge).contains("snaps past `base`"), "{}", arm(ridge));
    assert!(!arm("").contains("snaps past"));
}

#[test]
fn a_vent_is_as_open_as_its_narrowest_place() {
    let rise = |plate: &str| {
        let m = built(&format!("part case material PETG {{\n  body = box(80, 60, h: 40)\n  room = cut box(76, 56, h: 36) at {{x: 0, y: 0, z: 2}}\n  low = cut box(60, 6, h: 6) at {{x: 0, y: -15, z: -2}}\n  high = cut box(60, 6, h: 6) at {{x: 0, y: 15, z: 36}}\n{plate}}}\npart board reference {{ pcb = box(40, 20, h: 2) at {{x: 0, y: 0, z: 12}} }}\nheat 5 W in board\nambient 25 degC\ncheck air_rise(case) <= 200 K\n"));
        let d = detail(&m, "air_rise(case)").to_string();
        d.split_whitespace().find_map(|w| w.trim_start_matches('(').parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}"))
    };
    let (open, baffled) = (rise(""), rise("  baffle = add box(70, 14, h: 1.2) at {x: 0, y: 15, z: 36}\n"));
    assert!(baffled > 1.15 * open, "{open} {baffled}");
}

#[test]
fn a_hollow_is_placed_and_a_nut_lies_at_the_end_of_its_pocket() {
    let m = built("part a material PLA { body = box(40, 40, h: 20)\n  hole = cut sphere(d: 10) at {x: 5, y: 0, z: 10} }\n");
    let src = "part a material PLA { body = box(40, 40, h: 20) }\n";
    let out = ploceus_eval::digest(&m, src, "t.weave");
    assert!(out.contains("sealed hollow (10 x 10 x 10 mm round (5, 0, 10))"), "{out}");
    // The bolt comes from above; the pocket is cut from below by its place alone, its closed end up.
    let m = built("part a material PLA { body = box(30, 30, h: 14)\n  bolt = cut hole(M5 clearance) on body.top through\n  trap = cut hex(af: 8.2, h: 5) at {x: 0, y: 0, z: 0} }\nhardware M5x16 socket x1 at a.bolt nut: a.trap\n");
    assert!(!said(&m).contains("W0685"), "{}", said(&m));
}

#[test]
fn names_numbers_and_outlines_are_taken_as_written() {
    let plain = built("part base material PLA { plate = box(40, 30, h: 5)\n  post = add cylinder(d: 8, h: 10) on plate.top }\n");
    let own = built("part base material PLA { plate = box(40, 30, h: 5)\n  post = add cylinder(d: 8, h: 10) on base.plate.top }\n");
    assert_eq!(volume(&plain, 0), volume(&own, 0));
    let m = built("let web(g) = polygon([0, 0], [30 + g, 0], [30, 12])\npart p material PLA { body = web(2)(h: 4) }\n");
    assert!((volume(&m, 0) - 768.0).abs() < 1e-6);
    let m = built("part p material PLA { body = box(1, 1, h: 1) }\ncheck width(p.body) >= 0.0075\ncheck width(p.body) >= 1.0\n");
    let texts: Vec<&str> = m.checks.iter().map(|c| c.text.as_str()).collect();
    assert!(texts[0].ends_with(">= 0.0075") && texts[1].ends_with(">= 1"), "{texts:?}");
}

#[test]
fn a_pole_held_by_the_room_is_not_let_go() {
    let hung = |how: &str| said(&built(&format!("part pole material PLA {how} {{ rod = cylinder(d: 20, h: 80) at {{x: 0, y: 40, z: 5}} along -y }}\npart ring material PLA {{\n  body = cylinder(d: 44, h: 10) at {{x: 0, y: 5, z: 0}} along -y\n  bore = cut cylinder(d: 34, h: 12) at {{x: 0, y: 6, z: 0}} along -y\n}}\n")));
    assert!(!hung("reference fixed").contains("drops: `pole`"));
    let free = hung("reference");
    assert!(!free.contains("drops: `pole`") || free.contains("part pole reference fixed"), "{free}");
}
