//! End to end: source text -> exact parts, digest and located diagnostics.

use ploceus_eval::{Model, Status, evaluate};
use std::f64::consts::PI;

fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    ploceus_kernel::mass_props(p.body.as_ref().expect("body")).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{a} != {b}");
}
fn rr_area(w: f64, d: f64, r: f64) -> f64 {
    w * d - (4.0 - PI) * r * r
}

#[test]
fn sensor_box_builds_exactly() {
    let src = include_str!("../../../examples/sensor_box.weave");
    let m = evaluate(src);
    assert_eq!(m.diags.len(), 0, "{}", rendered(&m, src));
    // Box: rounded box, pocket, 4 posts, 4 blind pilots, a cable slot through one wall, a centre hole.
    let body = rr_area(50.0, 40.0, 3.0) * 18.0;
    let cavity = rr_area(46.0, 36.0, 1.0) * 16.0;
    let posts = 4.0 * PI * 9.0 * 4.0;
    let pilots = 4.0 * PI * 0.8 * 0.8 * 5.0;
    let slot = (5.0 * 5.0 + PI * 2.5 * 2.5) * 2.0; // 10 x 5 stadium through a 2 mm wall
    let mount = PI * 1.7 * 1.7 * 2.0;
    // Lid-screw bosses, r 2.25, concentric with the cavity's r 1 corners: the part inside
    // the cavity is a quarter disc, a quarter of the corner's own circle, and two strips.
    let (rb, strip) = (2.25f64, |a: f64, r: f64| (a * (r * r - a * a).sqrt() + r * r * (a / r).asin()) / 2.0);
    let boss = (PI * rb * rb / 4.0 + PI / 4.0 + 2.0 * strip(1.0, rb)) * 16.0;
    let taps = 4.0 * PI * 0.8 * 0.8 * 8.0;
    close(volume(&m, "box"), body - cavity + posts - pilots - slot - mount + 4.0 * boss - taps);
    let lid = rr_area(50.0, 40.0, 3.0) * 2.0 - 4.0 * PI * 1.2 * 1.2 * 2.0 - 200.0 * 2.0;
    close(volume(&m, "lid"), lid);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)));
    let d = ploceus_eval::digest(&m, src, "sensor_box.weave");
    assert!(d.contains("posts   cylinder d6 h4 on cavity.floor x4"), "{d}");
}

#[test]
fn typos_get_fixes() {
    let src = "part p material PLA {\n  a = box(20, 10, h: 5)\n  b = add cylinder(dia: 4, h: 3) on a.top\n  c = cut hole(d: 2, depth: 1) on a.topp\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`cylinder` has no argument `dia`") && r.contains("did you mean `d:`?"), "{r}");
    assert!(r.contains("`a` has no face `topp`") && r.contains("did you mean `a.top`?"), "{r}");
    assert!(r.contains("t.weave:3:"), "{r}");
}

#[test]
fn failures_cascade_and_the_rest_still_builds() {
    let src = "part p material PLA {\n  a = box(20, 10, h: 5)\n  b = add widget(3) on a.top\n  c = cut hole(d: 2, depth: 1) on b.top\n  d = cut hole(d: 2, depth: 1) on a.top at {x: 6}\n}\n";
    let m = evaluate(src);
    let p = &m.parts[0];
    let st: Vec<&Status> = p.features.iter().map(|f| &f.status).collect();
    assert_eq!(st, [&Status::Ok, &Status::Failed, &Status::Skipped("b".into()), &Status::Ok]);
    assert_eq!(m.errors(), 1, "only the root cause is reported:\n{}", rendered(&m, src));
    close(volume(&m, "p"), 1000.0 - PI * 1.0);
}

#[test]
fn units_and_dimensions() {
    let src = "param h = 1 cm\npart p material PLA {\n  a = box(2 cm, 10 mm, h: h)\n}\nlet bad = 5 mm + 30 deg\n";
    let m = evaluate(src);
    close(volume(&m, "p"), 20.0 * 10.0 * 10.0);
    let r = rendered(&m, src);
    assert!(r.contains("cannot use `+` on a length and an angle"), "{r}");
}

#[test]
fn missing_height_and_missed_cuts_are_reported() {
    let src = "part p material PLA {\n  a = box(20, 10)\n}\npart q material PLA {\n  a = box(20, 10, h: 5)\n  b = cut hole(d: 2, depth: 3) on a.top at {x: 50}\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("how tall?"), "{r}");
    assert!(r.contains("`b` does not change the part"), "{r}");
}

#[test]
fn param_ranges_are_enforced() {
    let m = evaluate("param wall = 1 in 1.6..4\n");
    assert_eq!(m.errors(), 1);
    assert!(m.diags[0].message.contains("outside its range"));
}

#[test]
fn through_wall_stops_at_the_cavity() {
    let src = "part p material PLA {\n  a = box(40, 40, h: 20)\n  c = cut pocket(inset: 3, depth: 17) on a.top\n  w = cut box(6, 4) on a.side(+x) at {z: 10} through wall\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "p"), 40.0 * 40.0 * 20.0 - 34.0 * 34.0 * 17.0 - 6.0 * 4.0 * 3.0);
}

#[test]
fn rows_and_grids_of_points() {
    let src = "part rail material PLA {\n  bar = box(120, 20, h: 6)\n  holes = cut hole(d: 4) on bar.top at row(6, 20) through\n  dots = cut hole(d: 2, depth: 1) on bar.bottom at grid(5, 2, 10, 8)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.diags.len(), 0, "{}", rendered(&m, src));
    close(volume(&m, "rail"), 14400.0 - 6.0 * PI * 4.0 * 6.0 - 10.0 * PI);
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("x6") && d.contains("x10"), "{d}");
}

#[test]
fn bottom_of_an_added_feature_points_to_its_top() {
    let src = "part p material PLA {\n  base = box(20, 20, h: 3)\n  boss = add cylinder(d: 8, h: 4) on base.bottom\n  tip = add cylinder(d: 4, h: 2) on boss.bottom\n  side = cut hole(d: 2, depth: 1) on base.side(+y)\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`boss.bottom` is the face `boss` stands on") && r.contains("`boss.top` is its far end"), "{r}");
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("on base.side(+y)"), "the + of a direction is printed: {d}");
}

#[test]
fn fillets_and_chamfers_on_selected_edges() {
    let src = "part p material PLA {\n  base = plate(60, 40, t: 4)\n  holes = cut hole(M3 clearance) on base.top at corners(50, 30) through\n  round = fillet base.edges(along: z) 3\n  csk = chamfer edges(base.top, holes) 0.5\n  lip = chamfer round.face.edges 0.2\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    let plate = 60.0 * 40.0 * 4.0 - (4.0 - PI) * 9.0 * 4.0 - 4.0 * PI * 1.7 * 1.7 * 4.0;
    let ring = 4.0 * 0.125 * 2.0 * PI * (1.7 + 0.5 / 3.0);
    // `lip`: the fillet faces' sharp edges (top and bottom arcs) only; their tangent seams are skipped.
    let p = &m.parts[0];
    assert_eq!(p.features[3].summary, "chamfer 0.5 on 4 edges");
    // Part of the top and bottom outlines (the corners, not the straight sides between).
    assert_eq!(p.features[4].summary, "chamfer 0.2 on 8 edges (4.7 mm each, part of the `base.bottom` and `base.top` outlines: 195 mm round each)");
    close(p.features[3].volume.unwrap(), plate - ring);
}

/// `fillet <edges> lo..hi`: the size runs from `lo` at the chain's -x (-y, -z) end to `hi`
/// at the other. Per unit length a fillet of radius r takes (1 - pi/4) r^2, so a radius
/// running 1 to 3 along 40 mm takes (1 - pi/4) 40 (1 + 3 + 9) / 3; 3 to 1 takes the same.
#[test]
fn fillet_size_ranges() {
    let src = "part a material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet body.top.edges(along: x) 1..3\n}\npart b material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet body.top.edges(along: x) 3..1\n}\npart c material PLA {\n  body = box(40, 30, h: 20)\n  r = chamfer body.top.edges(along: y) 0.5..2\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    let fillet = 2.0 * (1.0 - PI / 4.0) * 40.0 * 13.0 / 3.0;
    close(volume(&m, "a"), 40.0 * 30.0 * 20.0 - fillet);
    close(volume(&m, "b"), 40.0 * 30.0 * 20.0 - fillet);
    // A chamfer of setback s takes s^2 / 2 per unit length: 30 (0.25 + 1 + 4) / 6 per edge.
    close(volume(&m, "c"), 40.0 * 30.0 * 20.0 - 2.0 * 30.0 * (0.25 + 1.0 + 4.0) / 6.0);
    assert_eq!(m.parts[0].features[1].summary, "fillet 1..3 on 2 edges");
}

#[test]
fn fillet_size_range_errors() {
    let src = "part a material PLA {\n  post = cylinder(d: 20, h: 10)\n  r = fillet post.top.edges 1..2\n}\npart b material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet outside 1..2\n}";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("needs a start and an end") && r.contains("close in a loop"), "{r}");
    assert!(r.contains("`fillet outside` takes one size, not a range"), "{r}");
}

#[test]
fn edge_selection_errors() {
    let src = "part p material PLA {\n  a = box(20, 10, h: 5)\n  b = add cylinder(d: 4, h: 3) on a.top\n  c = fillet a.topp.edges 1\n  d = fillet edges(b.top, a.bottom) 1\n  e = fillet a.top 30\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("did you mean `a.top`?"), "{r}");
    assert!(r.contains("matches no sharp edges"), "{r}");
    assert!(r.contains("does not fit") && r.contains("largest fillet that fits"), "{r}");
}

#[test]
fn countersunk_and_counterbored_holes() {
    let src = "part p material PLA {\n  base = plate(60, 40, t: 8)\n  a = cut hole(M4 countersunk) on base.top at {x: -20} through\n  b = cut hole(M3 counterbore) on base.top through\n  c = add cone(d1: 12, d2: 8, h: 6) on base.bottom\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let frustum = |r0: f64, r1: f64, h: f64| PI / 3.0 * (r0 * r0 + r0 * r1 + r1 * r1) * h;
    let csk = PI * 2.25 * 2.25 * 8.0 + frustum(4.7, 2.25, 2.45) - PI * 2.25 * 2.25 * 2.45;
    let cb = PI * 1.7 * 1.7 * 8.0 + PI * (3.25 * 3.25 - 1.7 * 1.7) * 3.3;
    close(volume(&m, "p"), 60.0 * 40.0 * 8.0 - csk - cb + frustum(6.0, 4.0, 6.0));
}

#[test]
fn polygons_revolves_and_bolt_circles() {
    let src = "part shaft material PLA {\n  body = revolve(polygon([0, 0], [10, 0], [10, 20], [6, 24], [6, 40], [0, 40]))\n  ring = cut revolve(polygon([3, 0], [5, 0], [5, 1.5], [3, 1.5])) on body.side(5)\n}\npart bracket material PLA {\n  body = polygon([0, 0], [40, 0], [40, 5], [5, 5, 3], [5, 30], [0, 30], h: 20, r: 1)\n}\npart flange material PLA {\n  disc = cylinder(d: 60, h: 6)\n  bolts = cut hole(d: 5, depth: 6) on disc.top at circle(6, d: 46) \n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let frustum = PI / 3.0 * 4.0 * (100.0 + 60.0 + 36.0);
    close(volume(&m, "shaft"), PI * 100.0 * 20.0 + frustum + PI * 36.0 * 16.0 - PI * (25.0 - 9.0) * 1.5);
    let corner = 1.0 - PI / 4.0;
    close(volume(&m, "bracket"), (325.0 - 5.0 * corner + 9.0 * corner) * 20.0);
    close(volume(&m, "flange"), PI * 900.0 * 6.0 - 6.0 * PI * 6.25 * 6.0);
}

#[test]
fn cut_revolve_without_on_measures_up_z() {
    // Free-standing `cut revolve(...) at {x, y, z}` (no `on`, no `along`) measures y upward like
    // every other free-standing cutter, rather than flipping y into -z.
    let src = "part p material PLA {\n  outer = cylinder(d: 40, h: 16)\n  bore = cut revolve(polygon([0, -1], [10, -1], [12, 8], [10, 17], [0, 17])) at {x: 0, y: 0, z: 0}\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let p = m.parts.iter().find(|p| p.name == "p").unwrap();
    let bore = p.features.iter().find(|f| f.name == "bore").unwrap();
    assert!(bore.volume.unwrap().abs() > 5000.0, "expected full-height bore, volume {:?}", bore.volume);
    let (lo, hi) = bore.extent.unwrap();
    assert!((lo.z - 0.0).abs() < 1e-3 && (hi.z - 16.0).abs() < 1e-3, "unexpected bore z span: {lo:?}..{hi:?}");
}

#[test]
fn countersunk_hardware_warns_on_plain_hole() {
    let src = "part plate material PLA {\n  body = box(40, 40, h: 6)\n  screw = cut hole(M3 clearance) on body.top at {x: 0, y: 0} through\n}\nhardware M3x10 countersunk x1 at plate.screw \"test\"\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(m.diags.iter().any(|d| d.code == "W0583"), "expected W0583 warning, got: {:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.contains("no countersink; head sits above")), "notes: {:?}", m.notes);

    let ok_src = "part plate material PLA {\n  body = box(40, 40, h: 6)\n  screw = cut hole(M3 countersunk) on body.top at {x: 0, y: 0} through\n}\nhardware M3x10 countersunk x1 at plate.screw \"test\"\n";
    let m_ok = evaluate(ok_src);
    assert_eq!(m_ok.errors(), 0, "{}", rendered(&m_ok, ok_src));
    assert!(!m_ok.diags.iter().any(|d| d.code == "W0583"), "unexpected W0583 on countersunk hole: {:?}", m_ok.diags);
    assert!(m_ok.notes.iter().any(|n| n.contains("head sunk in")), "notes: {:?}", m_ok.notes);
}

#[test]
fn nested_joints_and_vector_slide() {
    let src = "part base material PLA { b = box(60, 60, h: 6) }\n\
part yoke material PLA {\n  d = cylinder(d: 30, h: 4) at {x: 0, y: 0, z: 8}\n  arm = add box(4, 10, h: 25) at [{x: -13, y: 0, z: 12}, {x: 13, y: 0, z: 12}]\n}\n\
part cradle material PLA { c = box(20, 14, h: 14) at {x: 0, y: 0, z: 24} }\n\
part slider material PLA { s = box(8, 8, h: 8) at {x: 0, y: 25, z: 10} }\n\
assembly {\n  yoke hinge +z at {x: 0, y: 0, z: 8} range [0, 360]\n  cradle hinge +x at {x: 0, y: 0, z: 30} range [-45, 45] on yoke\n  slider slide [0, -0.2, 1] range [0, 20]\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(!m.diags.iter().any(|d| d.code.starts_with('W')), "{}", rendered(&m, src));
    let cradle = m.joints.iter().find(|j| j.part == "cradle").unwrap();
    assert_eq!(cradle.parent.as_deref(), Some("yoke"));
    let mut vals = std::collections::HashMap::new();
    vals.insert("yoke", 90.0);
    vals.insert("cradle", 0.0);
    let xf = ploceus_eval::motion::world_pose(&m.joints, "cradle", &vals);
    assert!((xf.x.y - 1.0).abs() < 1e-6, "expected 90 deg z rotation, got {:?}", xf.x);
}

#[test]
fn hardware_lists_and_nut_traps() {
    let src = "part base material PLA {\n  b = box(60, 60, h: 8)\n  h1 = cut hole(M3 clearance) on b.top at {x: -20, y: 0} through\n  h2 = cut hole(M3 clearance) on b.top at {x: 20, y: 0} through\n  n1 = cut hex(M8 nut) on b.top at {x: 0, y: 0}\n  bad = cut hole(M8 clearance) on b.top at {x: 0, y: 20} through\n  sq = cut box(13.4, 13.4, 5) on b.top at {x: 0, y: -20}\n}\nhardware M3x10 socket x2 at [base.h1, base.h2]\nhardware M8 nut x1 at base.n1\nhardware M8 nut x1 at base.bad\nhardware M8 nut x1 at base.sq\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(m.notes.iter().any(|n| n.contains("base.h1") && n.contains("base.h2")), "notes: {:?}", m.notes);
    assert!(m.notes.iter().any(|n| n.contains("1x M8 nut at `base.n1`: pocket opens +z")), "notes: {:?}", m.notes);
    assert!(m.diags.iter().any(|d| d.code == "W0584" && d.message.contains("base.sq")), "{:?}", m.diags);
    // On the face round a plain hole it is a loose nut: said, not warned of.
    assert!(m.notes.iter().any(|n| n.contains("base.bad") && n.contains("loose on the face")) && !m.diags.iter().any(|d| d.message.contains("base.bad")), "{:?}", m.diags);
}

#[test]
fn min_wall_ignores_engraved_text_strokes() {
    let src = "part base material PLA {\n  b = box(40, 20, h: 5)\n  lbl = cut text(\"MON\", size: 6, depth: 0.5, bold: true) on b.top at {x: 0, y: 0}\n}\ncheck min_wall(base) >= 4\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "checks: {:?}", m.checks);
}

/// A small round on a big arc that is not a whole circle: the room check walks a fraction of
/// a millimetre in from the edge, closer than the sampled outline's chords sag inside the arc.
#[test]
fn small_fillet_on_big_partial_arcs_has_room() {
    let src = "part p material PLA {\n  a = cylinder(d: 140, h: 6)\n  c = cut cylinder(d: 120, h: 6) at {x: 70, y: 0, z: 0}\n  f = fillet outside 0.4\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    assert!(!r.contains("left sharp"), "{r}");
}

/// Rounds along outlines that turn sharp corners between round sides (overlapping cylinders
/// of different sizes, a cylinder merged with a box), rounding off and filling in: built
/// whole, each pair of rounds meeting in their own crease.
#[test]
fn rounds_meet_at_sharp_corners_between_round_sides() {
    // Nothing left sharp (W0524) and nothing refused.
    for src in [
        "part p material PLA {\n  a = cylinder(d: 30, h: 12)\n  b = add cylinder(d: 20, h: 12) at {x: 15, y: 0, z: 0}\n  f = fillet outside 1\n}\n",
        "part p material PLA {\n  a = cylinder(d: 30, h: 10)\n  b = add cylinder(d: 20, h: 10) at {x: 16, y: 0, z: 0}\n  c = add cylinder(d: 14, h: 10) at {x: 0, y: 16, z: 0}\n  f = fillet outside 0.6\n}\n",
        "part p material PLA {\n  a = cylinder(d: 30, h: 10)\n  b = add box(30, 12, h: 10) at {x: 15, y: 0, z: 0}\n  f = fillet outside 2\n}\n",
        "part p material PLA {\n  plate = box(80, 60, h: 4)\n  a = add cylinder(d: 24, h: 10) on plate.top at {x: -5, y: 0}\n  b = add cylinder(d: 16, h: 10) on plate.top at {x: 11, y: 0}\n  f = fillet edges(plate.top, [a, b]) 3\n}\n",
    ] {
        let m = evaluate(src);
        let r = rendered(&m, src);
        assert_eq!(m.errors(), 0, "{r}");
        assert!(!m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Warning), "{r}");
    }
}

/// A small round ear far out on a bigger disc: the outline's corners open wider than square,
/// so each round's run-out leans into the other wall, and at a large size the corner's cut
/// ends on a plane running close to the disc's axis.
#[test]
fn rounds_into_a_small_ear_build() {
    for (x, d) in [(22, 12), (23, 12), (22, 10)] {
        for size in ["0.2", "1", "3"] {
            for pick in ["outside", "a.top.edges"] {
                let src = format!("part p material PLA {{\n  a = cylinder(d: 40, h: 10)\n  b = add cylinder(d: {d}, h: 10) at {{x: {x}, y: 0, z: 0}}\n  f = fillet {pick} {size}\n}}\n");
                let m = evaluate(&src);
                let r = rendered(&m, &src);
                assert_eq!(m.diags.len(), 0, "x {x} d {d} {pick} {size}: {r}");
            }
        }
    }
}

#[test]
fn polygon_mistakes_are_located() {
    let src = "part p material PLA {\n  a = polygon([0, 0], [10, 10], [10, 0], [0, 10], h: 5)\n  b = polygon([0, 0], [10, 0], [10, 2], [0, 2], h: 5, r: 3)\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("crosses itself"), "{r}");
}

/// Volume a cylinder of radius r removes when drilled right through one of radius big > r,
/// axes crossing at right angles.
fn cross_bore(r: f64, big: f64) -> f64 {
    let n = 200_000;
    let s: f64 = (0..n)
        .map(|i| {
            let x = (i as f64 + 0.5) / n as f64 * r;
            (r * r - x * x).sqrt() * (big * big - x * x).sqrt()
        })
        .sum();
    8.0 * s * r / n as f64
}

#[test]
fn features_on_round_faces() {
    let src = "part shaft material PLA {\n  body = cylinder(d: 20, h: 40)\n  pin = cut hole(d: 4) on body.side at {angle: 90, z: 20} through\n}\npart rod material PLA {\n  block = box(20, 20, h: 20)\n  rod = add cylinder(d: 10, h: 30) on block.side(+x) at {z: 10}\n  pin = cut hole(d: 3) on rod.side at {x: 30, angle: 0} through\n}\npart hub material PLA {\n  hub = cylinder(d: 16, h: 10)\n  bore = cut hole(d: 8) on hub.top through\n  set = cut hole(d: 3) on hub.side at around(3, z: 5) through wall\n}\npart drilled material PLA {\n  body = box(20, 20, h: 40)\n  bore = cut hole(d: 6, depth: 30) on body.top\n  cross = cut hole(d: 4) on body.side(+x) at {z: 20} through\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "shaft"), PI * 100.0 * 40.0 - cross_bore(2.0, 10.0));
    close(volume(&m, "rod"), 8000.0 + PI * 25.0 * 30.0 - cross_bore(1.5, 5.0));
    // Each set-screw hole goes through the wall only: a d3 bore crossing a tube of radii 4..8.
    let one = (cross_bore(1.5, 8.0) - cross_bore(1.5, 4.0)) / 2.0;
    close(volume(&m, "hub"), PI * (64.0 - 16.0) * 10.0 - 3.0 * one);
    close(volume(&m, "drilled"), 16000.0 - PI * 9.0 * 30.0 - PI * 4.0 * 20.0 + cross_bore(2.0, 3.0));
}

#[test]
fn round_face_mistakes() {
    let src = "part p material PLA {\n  body = cylinder(d: 20, h: 40)\n  a = cut hole(d: 4, depth: 3) on body.side at {z: 60}\n  b = cut hole(d: 4, depth: 3) on body.top at {angle: 30}\n  c = cut pocket(inset: 1, depth: 2) on body.side\n  d = cut hole(d: 4, depth: 3) on body.side at {x: 0, y: 0, z: 10}\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    for code in ["E0536", "E0535", "E0534", "E0537"] {
        assert!(r.contains(code), "missing {code}:\n{r}");
    }
}

#[test]
fn tilted_features() {
    let src = "part slab material PLA {\n  body = box(40, 40, h: 20)\n  slant = cut hole(d: 6) on body.top tilt 30 toward +x through\n}\npart post material PLA {\n  base = box(30, 30, h: 5)\n  post = add cylinder(d: 6, h: 10) on base.top tilt 20 toward +y\n}\npart holder material PLA {\n  body = box(60, 60, h: 40)\n  px = cut hole(d: 12, depth: 30) on body.top at {x: 15} tilt 15 toward +x\n  ny = cut hole(d: 12, depth: 30) on body.top at {y: -15} tilt 15deg toward -y\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    // A hole straight through a slab at a tilt has an elliptical cross-section.
    close(volume(&m, "slab"), 32000.0 - PI * 9.0 * 20.0 / 30f64.to_radians().cos());
    // The face cuts a tilted cylinder through its axis point: the volume is still pi r^2 h.
    close(volume(&m, "post"), 4500.0 + PI * 9.0 * 10.0);
    close(volume(&m, "holder"), 144000.0 - 2.0 * PI * 36.0 * 30.0);
}

#[test]
fn tilt_mistakes() {
    let src = "part p material PLA {\n  body = box(40, 40, h: 20)\n  a = cut hole(d: 6) on body.top tilt 30 through\n  b = cut hole(d: 6) on body.top tilt 30 toward +z through\n  c = cut hole(d: 6) on body.top tilt 80 toward +x through\n  d = cut hole(M4 countersunk) on body.top tilt 10 toward +x through\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("needs a direction"), "{r}");
    assert!(r.contains("straight out of the face"), "{r}");
    assert!(r.contains("at most 75"), "{r}");
    assert!(r.contains("E0906"), "{r}");
}

#[test]
fn spheres_and_domes() {
    let src = "part ball material PLA {\n  ball = sphere(d: 20)\n}\npart knob material PLA {\n  stem = cylinder(d: 8, h: 20)\n  cap  = add dome(d: 16, h: 6) on stem.top\n}\npart tray material PLA {\n  body = box(60, 30, h: 10)\n  cups = cut dome(d: 12) on body.top at [{x: -15}, {x: 0}, {x: 15}]\n}\npart die material PLA {\n  body  = box(20, 20, h: 20)\n  round = intersect sphere(d: 27) at {z: 10}\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "ball"), 4.0 / 3.0 * PI * 1000.0);
    // A cap of base radius a and height h is part of a ball of radius (a^2 + h^2) / 2h.
    let big = (64.0 + 36.0) / 12.0;
    close(volume(&m, "knob"), PI * 16.0 * 20.0 + PI * 36.0 * (3.0 * big - 6.0) / 3.0);
    close(volume(&m, "tray"), 18000.0 - 3.0 * 2.0 / 3.0 * PI * 216.0);
    let die = m.parts.iter().find(|p| p.name == "die").unwrap();
    let (lo, hi) = die.body.as_ref().unwrap().bounds().unwrap();
    assert!((hi - lo - ploceus_geom::v3(20.0, 20.0, 20.0)).length() < 1e-6);
    let ball = m.parts.iter().find(|p| p.name == "ball").unwrap();
    let (lo, hi) = ball.body.as_ref().unwrap().bounds().unwrap();
    assert!((hi - lo - ploceus_geom::v3(20.0, 20.0, 20.0)).length() < 1e-6 && lo.z.abs() < 1e-9, "{lo:?} {hi:?}");
}

#[test]
fn free_placement_along_an_axis() {
    let src = "part hinge material PLA {\n  body  = plate(40, 25, t: 3)\n  gaps  = cut box(8, 6.2, h: 3) on body.top at [{x: -8, y: 9.4}, {x: 8, y: 9.4}] through\n  knuck = add cylinder(d: 6, h: 8) at [{x: -20, y: 9.5, z: 3}, {x: -4, y: 9.5, z: 3}, {x: 12, y: 9.5, z: 3}] along +x\n  pin   = cut hole(d: 2.2) at {y: 9.5, z: 3} along +x through\n}\npart rod material PLA {\n  rod = cylinder(d: 10, h: 100) along +y\n  pin = cut hole(d: 3, depth: 4) at {y: 20, z: -5} along +z\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let plate = 3000.0 - 2.0 * 8.0 * 6.2 * 3.0;
    close(volume(&m, "hinge"), plate + 3.0 * PI * 9.0 * 8.0 / 2.0 - 3.0 * PI * 1.21 * 8.0);
    // A blind hole 4 deep from the rod's underside, straight up: a cylinder of r 1.5 under a
    // round surface; just check it took less than a straight 4 mm cylinder and more than 3.
    let v = PI * 25.0 * 100.0 - volume(&m, "rod");
    assert!(v > PI * 2.25 * 3.0 && v < PI * 2.25 * 4.0, "{v}");
    let bad = "part p material PLA {\n  body = box(10, 10, h: 10)\n  a = cut hole(d: 2) on body.top at {x: 1} along +x through\n}\n";
    let m = evaluate(bad);
    assert!(rendered(&m, bad).contains("E0540"), "{}", rendered(&m, bad));
}

#[test]
fn shells() {
    let src = "part case material PLA {\n  body  = rounded_box(80, 60, h: 35, r: 6)\n  walls = shell body.top 2\n  posts = add cylinder(d: 6, h: 5) on walls.floor at corners(62, 42)\n}\npart cup material PLA {\n  cup    = cylinder(d: 40, h: 50)\n  hollow = shell cup.top 1.5\n}\npart float material PLA {\n  ball = sphere(d: 30)\n  void = shell 1.2\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "case"), rr_area(80.0, 60.0, 6.0) * 35.0 - rr_area(76.0, 56.0, 4.0) * 33.0 + 4.0 * PI * 9.0 * 5.0);
    close(volume(&m, "cup"), PI * 400.0 * 50.0 - PI * 18.5 * 18.5 * 48.5);
    close(volume(&m, "float"), 4.0 / 3.0 * PI * (15f64.powi(3) - 13.8f64.powi(3)));
    // Walls as thick as the rounding: a sharp corner inside.
    let sharp = "part p material PLA {\n  body = rounded_box(60, 40, h: 25, r: 2)\n  w = shell body.top 2\n}\n";
    let m = evaluate(sharp);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, sharp));
    close(volume(&m, "p"), rr_area(60.0, 40.0, 2.0) * 25.0 - 56.0 * 36.0 * 23.0);
    // ... and where a small rounding runs round over those.
    let thick = "part p material PLA {\n  body = rounded_box(60, 40, h: 25, r: 2)\n  e = fillet body.bottom.edges 1\n  w = shell body.top 2\n}\n";
    let m = evaluate(thick);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, thick));
    // (What the round takes: its section along the straights, and turned at the corners.)
    let (section, in_from_side) = (1.0 - PI / 4.0, (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)));
    let round = section * (2.0 * (56.0 + 36.0) + 2.0 * PI * (2.0 - in_from_side));
    close(volume(&m, "p"), rr_area(60.0, 40.0, 2.0) * 25.0 - round - 56.0 * 36.0 * 23.0);
    // A chamfered rim with walls thicker than the chamfer: the chamfer is filled back to the
    // sharp rim, whose bit of cylinder merges with the body's, and the inside is a plain
    // cylinder. The chamfer ring takes (1/2) c^2 at the centroid's radius.
    let rim = "part p material PLA {\n  body = cylinder(d: 40, h: 30)\n  ch = chamfer body.top.edges 1\n  w = shell body.bottom 2\n}\n";
    let m = evaluate(rim);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, rim));
    let ring = 0.5 * 2.0 * PI * (20.0 - 1.0 / 3.0);
    close(volume(&m, "p"), PI * 400.0 * 30.0 - ring - PI * 324.0 * 28.0);
}

/// Blends round corners that turn the other way: the rim of a rectangular hole (convex
/// edges meeting at an inside corner) and the foot of a rectangular boss (inside edges
/// meeting at an outside corner). Neighbouring tools meet in a mitre.
#[test]
fn mitred_blends_round_rectangular_openings_and_bosses() {
    let src = "part rim material PLA {\n  base = plate(70, 80, t: 10)\n  slot = cut box(20, 30, h: 10) on base.top through\n  r    = fillet [slot.opening.edges, base.bottom.edges] 3\n}\npart boss material PLA {\n  base = plate(70, 80, t: 1)\n  boss = add box(20, 10, h: 10) on base.top\n  r    = fillet boss.bottom.edges 4\n}\npart pocket material PLA {\n  base = box(60, 40, h: 20)\n  p    = cut box(30, 20, h: 8) on base.top\n  r    = fillet p.opening.edges 2\n  c    = chamfer edges(p.floor, p) 1\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    // Per unit length a fillet of radius r takes (1 - pi/4) r^2; each mitred corner piece is
    // int_0^r w(z)^2 dz = r^3 (2 - pi/2 - 1/3), cut twice at an outside corner, once more at
    // an inside one.
    let a = |r: f64| (1.0 - PI / 4.0) * r * r;
    let c = |r: f64| r.powi(3) * (2.0 - PI / 2.0 - 1.0 / 3.0);
    close(volume(&m, "rim"), 50000.0 - 500.0 * a(3.0) - 4.0 * c(3.0));
    close(volume(&m, "boss"), 5600.0 + 2000.0 + 60.0 * a(4.0) + 4.0 * c(4.0));
    close(volume(&m, "pocket"), 43200.0 - 100.0 * a(2.0) - 4.0 * c(2.0) + 50.0 - 4.0 / 3.0);
    // Inside edges meeting at inside corners: a sharp pocket's floor, a shell's floor.
    let src = "part pocket material PLA {\n  base = box(60, 40, h: 20)\n  p    = cut box(30, 20, h: 8) on base.top\n  r    = fillet edges(p.floor, p) 2\n}\npart case material PLA {\n  body = box(40, 30, h: 20)\n  w    = shell body.top 2\n  lip  = fillet w.floor.edges 1\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "pocket"), 43200.0 + 100.0 * a(2.0) - 4.0 * c(2.0));
    close(volume(&m, "case"), 24000.0 - 36.0 * 26.0 * 18.0 + 124.0 * a(1.0) - 4.0 * c(1.0));
}

/// A feature grown from a side face names its flat sides by the world direction they face.
#[test]
fn sides_are_named_by_world_direction() {
    let src = "part hook material PLA {\n  body = box(40, 4, 60)\n  arm  = add box(10, 6, 35) on body.side(+y) at {z: 3}\n  lip  = add box(10, 6, 15) on arm.side(+z) at {y: 34}\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "hook"), 9600.0 + 2100.0 + 900.0);
}

/// Involute spur gears: the arc-flank outline is within 0.05% of the exact involute's area.
#[test]
fn spur_gears() {
    let src = "part g material PLA {\n  body = gear(teeth: 20, module: 2, h: 8)\n}\npart bad material PLA {\n  body = gear(teeth: 3, module: 2, h: 8)\n}\n";
    let m = evaluate(src);
    let v = volume(&m, "g");
    // Exact involute outline area (dense polyline), times the thickness.
    assert!((v - 9808.844).abs() < 0.0005 * 9808.844, "{v}");
    let out = rendered(&m, src);
    assert!(out.contains("E0329") && out.contains("at least 6 teeth"), "{out}");
}

/// A funnel: a revolved outline shelled open at both flat ends (`top` and `bottom` name a
/// revolve's flat ends), and the same from a cylinder and a cone.
#[test]
fn funnel_shells_open_at_both_ends() {
    let src = "part a material PLA {\n  spout = cylinder(d: 20, h: 30)\n  cone  = add cone(d1: 20, d2: 80, h: 60) on spout.top\n  walls = shell spout.bottom, cone.top 1.5\n}\npart b material PLA {\n  body  = revolve(polygon([0, 0], [10, 0], [10, 30], [40, 90], [0, 90]))\n  walls = shell [body.top, body.bottom] 1.5\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    // Inside: the spout bore (r 8.5) up to where it meets the cone moved in by 1.5 square to it.
    let d = 1.5 / (0.5f64.atan()).cos();
    let zj = 30.0 + (8.5 + d - 10.0) / 0.5;
    let r = |z: f64| 10.0 + (z - 30.0) * 0.5 - d;
    let (r0, r1) = (r(zj), r(90.0));
    let inner = PI * 8.5 * 8.5 * zj + PI / 3.0 * (90.0 - zj) * (r0 * r0 + r0 * r1 + r1 * r1);
    let outer = PI * 100.0 * 30.0 + PI / 3.0 * 60.0 * (100.0 + 400.0 + 1600.0);
    close(volume(&m, "a"), outer - inner);
    close(volume(&m, "b"), outer - inner);
}

/// Flat faces cutting a cone off its axis (hyperbolas): a D-flat across a taper, a slab off
/// the side of a cone tip. Volumes from numerical integration of the cross-sections.
#[test]
fn flat_cuts_across_cones() {
    let src = "part a material PLA {\n  body = cone(d1: 40, d2: 20, h: 20)\n  flat = cut box(30, 10, h: 30) at {x: 0, y: 12, z: -5} along +z\n}\npart b material PLA {\n  body = cylinder(d: 30, h: 10)\n  tip  = add cone(d1: 30, d2: 10, h: 15) on body.top\n  slab = cut box(40, 40, h: 40) at {x: 26, y: 0, z: -5} along +z\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!((volume(&m, "a") - 11528.56).abs() < 0.05, "{}", volume(&m, "a"));
    assert!((volume(&m, "b") - 9501.95).abs() < 0.05, "{}", volume(&m, "b"));
}

/// A ring (torus) across a cylinder's side, off its axis: a mug handle joined on, and the
/// same ring cut in. Volumes from integrating over the torus (the cylinder cuts each circle of it at a known angle).
#[test]
fn torus_meets_a_cylinder_off_its_axis() {
    let ring = "revolve(polygon([13, -6, 6], [25, -6, 6], [25, 6, 6], [13, 6, 6])) at {x: 40, y: 0, z: 47.5} along +y";
    let src = format!("part mug material PLA {{\n  body = cylinder(d: 80, h: 95)\n  handle = add {ring}\n}}\npart cup material PLA {{\n  body = cylinder(d: 80, h: 95)\n  groove = cut {ring}\n}}\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    assert!((volume(&m, "mug") - 484298.4125).abs() < 1e-3, "{}", volume(&m, "mug"));
    assert!((volume(&m, "cup") - 470796.7937).abs() < 1e-3, "{}", volume(&m, "cup"));
}

/// A mug: a shelled cylinder and a half-ring handle (`start:` turns where it begins) whose
/// flat ends lie inside the wall.
#[test]
fn mug_with_a_half_ring_handle() {
    let src = "part mug material PLA {\n  body   = cylinder(d: 80, h: 95)\n  walls  = shell body.top 3\n  handle = add revolve(polygon([13, -6, 6], [25, -6, 6], [25, 6, 6], [13, 6, 6]), angle: 180, start: -90) at {x: 38.5, y: 0, z: 50} along -y\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!((volume(&m, "mug") - 88281.4981).abs() < 1e-3, "{}", volume(&m, "mug"));
}

/// A pocket follows its face: round on a round top, rounded corners `inset` in from rounded ones.
#[test]
fn pockets_follow_round_and_rounded_faces() {
    let src = "part p material PLA {\n  body = cylinder(d: 80, h: 95)\n  cup = cut pocket(inset: 3, depth: 90) on body.top\n}\npart q material PLA {\n  body = rounded_box(60, 40, h: 20, r: 8)\n  tray = cut pocket(inset: 2, depth: 18) on body.top\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "p"), PI * 1600.0 * 95.0 - PI * 37.0 * 37.0 * 90.0);
    close(volume(&m, "q"), rr_area(60.0, 40.0, 8.0) * 20.0 - rr_area(56.0, 36.0, 6.0) * 18.0);
}

/// Parts are placed where they are assembled: a first feature keeps its `at` height, `spin`
/// turns a gear half a tooth into mesh, and parts that fill the same space are reported.
#[test]
fn parts_are_placed_in_the_assembly() {
    let src = "param h = 20\npart box material PLA {\n  body = box(40, 30, h: h)\n}\npart lid material PLA {\n  plate = box(40, 30, h: 2) at {x: 0, y: 0, z: h}\n}\npart wheel material PLA {\n  body = gear(teeth: 24, module: 1.5, h: 6) at {y: 60}\n}\npart pinion material PLA {\n  body = gear(teeth: 12, module: 1.5, h: 6) at {x: 27, y: 60} spin 180 / 12\n}\npart clash material PLA {\n  body = gear(teeth: 12, module: 1.5, h: 6) at {x: -27, y: 60}\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let lid = m.parts.iter().find(|p| p.name == "lid").unwrap().body.as_ref().unwrap();
    let (lo, hi) = lid.bounds().unwrap();
    close(lo.z, 20.0);
    close(hi.z, 22.0);
    let out = rendered(&m, src);
    // The spun pinion meshes; the unspun one collides tooth on tooth.
    assert!(out.contains("W0520") && out.contains("`wheel` and `clash` overlap"), "{out}");
    assert!(!out.contains("`pinion`"), "{out}");
    // Two parts touching face to face do not overlap.
    assert!(!out.contains("`box` and `lid`"), "{out}");
}

/// On a face, a coordinate off the face is dropped, and the build says so.
#[test]
fn at_off_the_face_is_reported() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 20)\n  a = add cylinder(d: 5, h: 5) on body.top at {x: 5, z: 3}\n  b = add cylinder(d: 5, h: 5) on body.top at {x: -5, z: 20}\n  c = cut slot(20, 4, depth: 3) on body.top at {x: 10} spin 90\n}\n";
    let m = evaluate(src);
    let out = rendered(&m, src);
    assert!(out.contains("W0512") && out.contains("-17 mm off the face"), "{out}");
    assert_eq!(out.matches("W0512").count(), 1, "{out}");
    let slot = 16.0 * 4.0 + PI * 4.0;
    close(volume(&m, "p"), 24000.0 + 2.0 * PI * 6.25 * 5.0 - slot * 3.0);
}

/// A flat face meeting a fillet's torus off its axis: a block added against a rounded box
/// whose bottom edges were filleted first, and a flat cut across a cylinder's rounded top.
/// Exact volumes from integrating the cross-sections (independent of the kernel).
#[test]
fn flat_faces_meet_fillet_corners() {
    let src = "part a material PLA {\n  body = rounded_box(60, 30, h: 40, r: 4)\n  r = fillet body.bottom.edges 1.5\n  a = add box(60, 20, h: 15) at {x: 0, y: -24, z: 0}\n}\npart b material PLA {\n  body = cylinder(d: 40, h: 20)\n  r = fillet body.top.edges 3\n  c = cut box(50, 10, h: 30) at {x: 0, y: 17, z: 0}\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert!((volume(&m, "a") - 88560.127744).abs() < 1e-3, "{}", volume(&m, "a"));
    assert!((volume(&m, "b") - 21387.064238).abs() < 1e-3, "{}", volume(&m, "b"));
}

/// Two quiet mistakes made loud: a blind cut that runs out through another face is noted
/// in the digest, and a later feature with no placement at all is a warning.
#[test]
fn breakouts_and_unplaced_features_are_reported() {
    let src = "part p material PLA {\n  body = box(80, 30, h: 28)\n  ok = cut hole(d: 6, depth: 20) on body.top at {x: 0}\n  out = cut hole(d: 12, depth: 20) on body.top at {x: 35}\n  lost = cut hole(d: 2, depth: 5)\n}\n";
    let m = evaluate(src);
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("also opens through body.side(+x)"), "{d}");
    assert_eq!(d.matches("also opens").count(), 1, "{d}");
    let out = rendered(&m, src);
    assert!(out.contains("W0513") && out.contains("`lost` is not placed"), "{out}");
    assert_eq!(out.matches("W0513").count(), 1, "{out}");
}

/// Screw paths: where a screw through a clearance hole first bites, and any gap on the way.
/// `M2.5` is one word.
#[test]
fn screw_paths_are_reported() {
    let src = "part box material PLA {\n  body = box(40, 30, h: 20)\n  cav = cut pocket(inset: 2, depth: 18) on body.top\n  posts = add cylinder(d: 5, h: 6) on cav.floor at {x: -12}, {x: 12}\n  pilots = cut hole(M2.5 tap, depth: 5) on posts.top\n}\npart lid material PLA {\n  plate = box(40, 30, h: 2) at {x: 0, y: 0, z: 20}\n  screws = cut hole(M2.5 clearance) on plate.top at {x: -12}, {x: 12} through\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0);
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("M2.5 through `lid.screws` x2 first bite into `box` 14 mm below the hole's face (through 2 mm of `lid`, then 12 mm of air: a hole it passes freely, or a gap)"), "{d}");
}

/// An outline placed `along` a level direction reads as seen from the side: its second
/// coordinate is up (+z) whichever way it runs, and its far end is still `top`.
#[test]
fn side_outlines_stay_upright() {
    for dir in ["+y", "-y", "+x", "-x"] {
        let src = format!(
            "part s material PLA {{\n  w = polygon([-40, 0], [40, 0], [40, 12], [-25, 12], [-15, 90], [-28, 90], [-40, 12], h: 70) at {{x: 0, y: 0, z: 0}} along {dir}\n  k = add box(4, 4, h: 5) on w.top at {{x: 0, y: 0, z: 6}}\n}}\n"
        );
        let m = evaluate(&src);
        let b = m.parts[0].body.as_ref().unwrap();
        let (lo, hi) = b.bounds().unwrap();
        assert!((lo.z - 0.0).abs() < 1e-9 && (hi.z - 90.0).abs() < 1e-9, "{dir}: z {}..{}", lo.z, hi.z);
        let along = match dir { "+y" => hi.y, "-y" => -lo.y, "+x" => hi.x, _ => -lo.x };
        assert!((along - 75.0).abs() < 1e-9, "{dir}: the box on w.top should stand on the far end, reach {along}");
        close(volume(&m, "s"), 143640.0 + 80.0);
    }
}

/// What agents write naturally: `reference x { }`, `depth:` on any cut, `size.w`,
/// `corner(+x+y)`; and a fillet on a tilted cut's opening.
#[test]
fn natural_spellings_build() {
    let src = "param s = size(60, 40)\nreference phone {\n  body = box(70, 8, h: 150) at {x: 0, y: 0, z: 30}\n}\npart a material PLA {\n  body = rounded_box(s.w, s.d, h: 30, r: 5)\n  c = cut box(10, 10, depth: 5) on body.top at {x: -15}\n  b = add cylinder(d: 3, h: 2) on body.corner(+x+y)\n  t = cut box(10, 6, depth: 8) on body.top at {x: 12} tilt 15 toward -y\n  f = fillet t.opening.edges 1\n  g = fillet body.corner(-x-y).edges 1\n}\n";
    let m = evaluate(src);
    let out = ploceus_eval::digest(&m, src, "t.weave");
    assert_eq!(m.errors(), 0, "{out}");
    assert!(out.contains("part phone (reference)"), "{out}");
    assert!(out.contains("on body.corner(+x+y)"), "{out}");
    assert!(out.contains("fillet 1 on 4 edges"), "{out}");
    // The boss on the corner sits in the middle of the corner's arc, outside the body.
    let (_, hi) = m.parts[1].body.as_ref().unwrap().bounds().unwrap();
    close(hi.x, 25.0 + 7.0 * 0.5f64.sqrt() + 1.5 * 0.5f64.sqrt());
}

/// Copies of a cut in the air, copies on top of copies, a screw no driver reaches, and a
/// fillet that takes a hole's rim with the outline: all said.
#[test]
fn copies_and_screws_are_reported() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  ears = add box(8, 4, h: 6) on body.side(-x, +x)\n  a = cut hole(d: 3, depth: 4) on body.top at [{x: 0}, {x: 200}]\n  e = cut hole(M3 clearance) on ears.side(+z) at [{x: -24}, {x: 24}] through\n  post = add box(6, 6, h: 20) on body.top at {x: -15, y: -10}\n  roof = add box(40, 8, h: 3) on post.top at {x: 0, y: -10}\n  s = cut hole(M4 clearance) on body.top at {x: 10, y: -10} through\n  f = fillet body.top.edges 0.5\n}\n";
    let m = evaluate(src);
    let out = ploceus_eval::digest(&m, src, "t.weave");
    assert!(out.contains("W0514") && out.contains("1 of the 2 copies of `a` cut nothing"), "{out}");
    // Each point lies on one ear: one hole on each, not every point on every ear.
    assert!(!out.contains("W0515") && out.contains("hole d3.4") , "{out}");
    assert!(out.contains("W0522") && out.contains("p.s"), "{out}");
    assert!(out.contains("along `a`"), "{out}");
}

/// A cut along a direction, from a point outside the body, `through`: it goes all the way.
#[test]
fn through_along_from_outside_reaches_the_far_side() {
    let src = "part a material PLA {\n  body = box(60, 40, h: 30)\n  win = cut polygon([-10, 5], [10, 5], [0, 20]) at {x: -50, y: 0, z: 0} along +x through\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0);
    close(volume(&m, "a"), 72000.0 - 150.0 * 60.0);
}

/// Nut traps and D-shaft bores: sizes from the tables, volumes exact.
#[test]
fn hex_and_d_flat_shapes() {
    let src = "part k material PLA {\n  body = cylinder(d: 20, h: 15)\n  bore = cut hole(d: 6, flat: 4.5, depth: 10) on body.bottom\n  trap = cut hex(M3 nut) on body.top\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0);
    let (r, y0) = (3.0f64, 1.5f64);
    let d_area = PI * r * r - (r * r * (y0 / r).acos() - y0 * (r * r - y0 * y0).sqrt());
    let hex_area = 3f64.sqrt() / 2.0 * 5.8 * 5.8;
    close(volume(&m, "k"), PI * 100.0 * 15.0 - d_area * 10.0 - hex_area * 2.6);
}

/// Part modifiers are checked; a fillet with no room names what is in its way.
#[test]
fn modifiers_and_blocked_fillets_explained() {
    let m = evaluate("part desk reference part {\n  b = box(10, 10, h: 2)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0108"));
    let src = "part p material PLA {\n  body = box(40, 30, h: 20)\n  cav = cut pocket(inset: 2, depth: 18) on body.top\n  f = fillet body.top.edges 1.2\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`body` and `cav` are less than 2.4 mm apart"), "{r}");
}

/// Gaps and contacts between parts are measured and reported.
#[test]
fn gaps_between_parts_are_reported() {
    let src = "part pot material PLA {\n  b = cylinder(d: 40, h: 30) at {x: 0, y: 0, z: 5}\n}\npart saucer material PLA {\n  b = cylinder(d: 60, h: 5)\n}\npart cap material PLA {\n  b = box(10, 10, h: 2) at {x: 0, y: 0, z: 35.5}\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("`pot` touches `saucer` over x -20..20, y -20..20, z 5"), "{r}");
    assert!(r.contains("`pot` to `cap` 0.5 mm at the closest"), "{r}");
}

/// A pocket follows a straight-sided face's outline; one that runs out of leaning sides warns.
#[test]
fn pockets_follow_polygon_faces() {
    let src = "part p material PLA {\n  body = polygon([0,0],[40,0],[40,10],[10,10],[10,40],[0,40], h: 20)\n  cav = cut pocket(inset: 2, depth: 18) on body.top\n}\ncheck volume(p.cav) >= 1 ml\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(m.errors() == 0 && !r.contains("warning"), "{r}");
    // The L's outline moved in by 2: a 36 x 6 leg and a 6 x 30 leg.
    close(volume(&m, "p"), 700.0 * 20.0 - (36.0 * 6.0 + 6.0 * 30.0) * 18.0);
    let src = "part p material PLA {\n  body = cone(d1: 60, d2: 90, h: 70)\n  cav = cut pocket(inset: 2, depth: 60) on body.top\n}\n";
    let m = evaluate(src);
    assert!(rendered(&m, src).contains("W0523"));
}

/// A part's first feature can stand on another part's face, and follows it there.
#[test]
fn parts_stand_on_other_parts() {
    let src = "part stand material PLA {\n  body = box(60, 40, h: 30)\n  slot = cut box(50, 12, depth: 15) on body.top tilt 15 toward -y\n}\npart phone reference {\n  ph = box(45, 9, h: 150) on stand.slot.floor\n  cam = cut hole(d: 5, depth: 2) on ph.top\n}\npart bad material PLA {\n  b = box(10, 10, h: 10)\n  c = add box(5, 5, h: 5) on stand.body.top\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("(facing +z tilted 15° toward +y)"), "{r}");
    assert!(r.contains("`stand` touches `phone`"), "{r}");
    assert!(!r.contains("`stand` and `phone` overlap"), "{r}");
    assert!(r.contains("E0513"), "{r}");
}

/// Faces can be named by the way they face; corners left sharp next to rounds are listed.
#[test]
fn facing_and_sharp_corners() {
    let src = "part p material PLA {\n  body = box(40, 40, h: 40)\n  ledge = add box(30, 10, h: 20) on body.side(-y) at {z: 20}\n  s = cut hole(d: 5, depth: 3) on ledge.facing(+z)\n  g = cut hole(d: 5, depth: 3) on ledge.facing(+y)\n  r = fillet body.top.edges 2\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("s      hole d5 on ledge.facing(+z)"), "{r}");
    assert!(r.contains("`ledge` has no flat face facing +y"), "{r}");
    // The four upright corners of the body run into the rounded top.
    assert!(r.contains("sharp outside edges beside the rounds and bevels on `p`: 4 (4 along z"), "{r}");
}

/// `fillet outside` rounds every sharp outside edge it has room for, hole rims excepted.
#[test]
fn fillet_outside_rounds_what_fits() {
    // A plain box: all 12 edges, as one rounded block (a soap bar).
    let src = "part p material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet outside 2\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(m.errors() == 0 && r.contains("fillet 2 on outside: 12 edges"), "{r}");
    assert!(!r.contains("sharp outside edges running into"), "{r}");
    // An open box with 2 mm walls: the outline takes 1.5, the rim gets what is left.
    let src = "part p material PLA {\n  body = box(40, 30, h: 20)\n  cav = cut pocket(inset: 2, depth: 18) on body.top\n  h = cut hole(d: 3) on body.side(+x) at {z: 10} through wall\n  r = fillet outside 1.5\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(m.errors() == 0, "{r}");
    assert!(r.contains("hole rims left sharp"), "{r}");
    assert!(r.contains("where there is less room at 0.375") || r.contains("left sharp:"), "{r}");
}

/// Components: built once per set of arguments, placed like shapes, faces named through them.
#[test]
fn components_place_and_name_faces() {
    let src = "component standoff(h, d: 7) {\n  body = cylinder(d: d, h: h)\n  bore = cut hole(M3 tap, depth: h - 1) on body.top\n}\npart box material PLA {\n  body  = box(80, 60, h: 30)\n  cav   = cut pocket(inset: 2, depth: 28) on body.top\n  posts = add standoff(h: 6) on cav.floor at corners(60, 40)\n  pins  = cut hole(d: 1.5, depth: 2) on posts.bore.floor\n  side  = add standoff(12, d: 10) on body.side(-x) at {z: 15}\n}\npart spacer material PLA {\n  body = standoff(h: 25) at {x: 70}\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(r.contains("standoff(h: 6) on cav.floor x4") && r.contains("[x -33.5..33.5, y -23.5..23.5, z 2..8]"), "{r}");
    assert!(r.contains("[x -52..-40, y -5..5, z 10..20]"), "{r}");
    assert!(r.contains("part spacer (PLA): 7 x 7 x 25 mm"), "{r}");
    // Wrong arguments and names are explained.
    let bad = "component peg(h) {\n  body = cylinder(d: 4, h: h)\n}\npart p material PLA {\n  body = box(20, 20, h: 5)\n  a = add peg(hh: 3) on body.top\n  b = add peg() on body.top\n}\n";
    let m = evaluate(bad);
    let r = ploceus_eval::digest(&m, bad, "t.weave");
    assert!(r.contains("has no parameter `hh`") && r.contains("did you mean `h`"), "{r}");
    assert!(r.contains("component `peg` needs `h`"), "{r}");
}

/// Screw heads: which side they are on, and a warning when the screws come out where the
/// part itself is in the way of the wall they screw into.
#[test]
fn screw_head_side_and_blocked_mounting_face() {
    let wrong = "part shelf material PLA {\n  back  = box(60, 4, h: 50)\n  ledge = add box(60, 4, h: 60) on back.side(-y) at {z: 22}\n  holes = cut hole(M4 countersunk) on back.side(+y) at [{x: -20, z: 40}, {x: 20, z: 40}] through wall\n}\n";
    let m = evaluate(wrong);
    let r = ploceus_eval::digest(&m, wrong, "t.weave");
    assert!(r.contains("screw heads on the +y side, screws pointing -y"), "{r}");
    assert!(r.contains("W0525") && r.contains("reaches 60 mm past that"), "{r}");
    let right = wrong.replace("on back.side(+y) at", "on back.side(-y) at");
    let m = evaluate(&right);
    let r = ploceus_eval::digest(&m, &right, "t.weave");
    assert!(r.contains("screw heads on the -y side") && !r.contains("W0525"), "{r}");
}

/// An opening through a wall says what stands close behind it.
#[test]
fn what_stands_behind_an_opening() {
    let src = "part box material PLA {\n  body  = box(80, 60, h: 35)\n  cav   = cut pocket(inset: 2, depth: 33) on body.top\n  posts = add cylinder(d: 7, h: 5) on cav.floor at corners(64, 44)\n  jack  = cut hole(d: 8) on body.side(+x) at {y: 20, z: 6} through wall\n  usb   = cut slot(10, 4) on body.side(+x) at {z: 20} through wall\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("`posts` is 4.6 mm in from the outside, behind the opening"), "{r}");
    let usb = r.lines().find(|l| l.trim_start().starts_with("usb")).unwrap_or("");
    assert!(!usb.contains("behind the opening"), "{r}");
}

/// A feature placed by coordinates that stops just short of another (an off-by-half), and a
/// screw hole with too thin a web to the edge.
#[test]
fn near_misses_and_thin_webs() {
    let src = "part b material PLA {\n  plate = box(50, 5, h: 70)\n  arm   = add box(50, 100, h: 5) at {x: 0, y: 47.5, z: 65}\n  brace = add box(6, 80, h: 5) at {x: 0, y: 44, z: 30}\n  ok    = add box(6, 4, h: 20) at {x: 0, y: 4.5, z: 10}\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("W0526") && r.contains("`brace` stops 1.5 mm short of `plate`"), "{r}");
    assert!(!r.contains("`ok` stops"), "{r}");
    let src = "part pad material PLA {\n  body = cylinder(d: 26, h: 4)\n  m = cut hole(M2 clearance) on body.top at corners(16, 16) through\n  ok = cut hole(M2 tap, depth: 3) on body.top at {x: 0, y: 0}\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("W0527") && r.contains("screw hole `m`"), "{r}");
    assert!(!r.contains("screw hole `ok`"), "{r}");
}

/// Hollows nothing modelled sits in are listed with their sizes; a reference part in one
/// takes it off the list.
#[test]
fn empty_hollows_are_listed() {
    let src = "part holder material PLA {\n  body = box(90, 20, h: 35)\n  slot = cut box(80, 5, depth: 30) on body.top\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("note[N0101] hollows open to the top with nothing modelled in them") && r.contains("`holder.slot` 80 x 5 x 30 mm"), "{r}");
    let with = format!("{src}part card reference {{\n  c = box(78, 1, h: 50) on holder.slot.floor\n}}\n");
    let m = evaluate(&with);
    let r = ploceus_eval::digest(&m, &with, "t.weave");
    assert!(!r.contains("N0101"), "{r}");
}

/// A counterbore or countersink deeper than the plate leaves the screw head nothing to sit on.
#[test]
fn head_deeper_than_the_plate() {
    let src = "part lid material PLA {\n  body = plate(60, 40, t: 2.4)\n  s = cut hole(M3 counterbore) on body.top at corners(50, 30) through\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("W0528") && r.contains("2.4 mm thick"), "{r}");
    let ok = src.replace("t: 2.4", "t: 5");
    let m = evaluate(&ok);
    let r = ploceus_eval::digest(&m, &ok, "t.weave");
    assert!(!r.contains("W0528"), "{r}");
}

/// A mirrored body is valid, keeps its volume, and its mirror lies where the reflection says,
/// for every kind of surface and curve (fillets, cross holes, tori, section curves).
#[test]
fn mirrored_bodies_are_valid() {
    use ploceus_geom::frame::Mirror;
    use ploceus_geom::v3;
    let designs = [
        "part k material PLA {\n  body = cylinder(d: 35, h: 16)\n  top = fillet body.top.edges 3\n  bore = cut hole(d: 6, flat: 4.5, depth: 12) on body.bottom\n  grip = cut box(2, 3, depth: 2) on body.side at around(12)\n}\n",
        "part t material PLA {\n  body = box(40, 30, h: 20)\n  cross = cut hole(d: 8) on body.side(+x) at {y: 0, z: 12} through\n  up = cut hole(d: 10) on body.top at {x: 6, y: 0} through\n  e = fillet body.top.edges 2\n}\n",
        "part m material PLA {\n  body = cylinder(d: 80, h: 90)\n  in = shell body.top 3\n  handle = add tube(od: 50, wall: 8, h: 12) on body.side at {angle: 0, z: 45}\n}\n",
    ];
    for src in designs {
        let m = evaluate(src);
        assert_eq!(m.errors(), 0, "{:?}", m.diags);
        let b = m.parts[0].body.as_ref().unwrap();
        let v = ploceus_kernel::mass_props(b).volume;
        for mir in [
            Mirror::new(v3(0.0, 0.0, 0.0), v3(1.0, 0.0, 0.0)),
            Mirror::new(v3(0.0, 4.0, 0.0), v3(0.0, 1.0, 0.0)),
            Mirror::new(v3(3.0, -2.0, 5.0), v3(0.3, 0.5, 0.8)),
        ] {
            let mb = b.mirrored(&mir);
            let rep = ploceus_kernel::check::check(&mb);
            assert!(rep.is_valid(), "{src}: {rep:?}");
            let mv = ploceus_kernel::mass_props(&mb).volume;
            assert!((mv - v).abs() < 1e-6 * v, "{src}: volume {v} -> {mv}");
            // Edge curves land on the mirrored points and end at their vertices, about as
            // closely as the originals do (a fillet corner's vertex is a double root of a
            // section, known to ~1e-6 in any frame).
            let off = |b: &ploceus_kernel::topo::Body, e: &ploceus_kernel::topo::Edge| {
                let (a, z) = (e.curve.eval(e.t0), e.curve.eval(e.t1));
                (a - b.vertices[e.start.0 as usize].point).length().max((z - b.vertices[e.end.0 as usize].point).length())
            };
            for (e, eo) in mb.edges.iter().zip(&b.edges) {
                assert!(off(&mb, e) < off(b, eo).max(1e-6) * 2.0, "{src}: edge ends {} vs {}", off(&mb, e), off(b, eo));
            }
            // A union of the body and its mirror is a valid solid too (tori meeting off a
            // common axis go through the general intersection), and so is their overlap:
            // vol(A u B) + vol(A n B) = vol(A) + vol(B).
            let t = std::time::Instant::now();
            let u = ploceus_kernel::boolean(b, &mb, ploceus_kernel::BoolOp::Union).unwrap_or_else(|e| panic!("{src}: union with its mirror {mir:?}: {e:?}"));
            let r = ploceus_kernel::check::check(&u);
            assert!(r.is_valid(), "{src}: union with its mirror {mir:?}: {r:?}");
            let i = match ploceus_kernel::boolean(b, &mb, ploceus_kernel::BoolOp::Intersect) {
                Ok(i) => i,
                // Holes mirrored across a plane they touch meet along a line: their overlap
                // pinches to zero thickness there, which is refused.
                Err(e) if e.message.contains("zero thickness") => continue,
                Err(e) => panic!("{src}: overlap with its mirror {mir:?}: {e:?}"),
            };
            assert!(ploceus_kernel::check::check(&i).is_valid());
            let (vu, vi) = (ploceus_kernel::mass_props(&u).volume, ploceus_kernel::mass_props(&i).volume);
            eprintln!("{mir:?}: union {vu:.6} + overlap {vi:.6} vs {:.6} ({:?})", 2.0 * v, t.elapsed());
            assert!((vu + vi - 2.0 * v).abs() < 1e-6 * v, "{src}: {mir:?}: union {vu} + overlap {vi} != 2 x {v}");
        }
    }
}

/// Joints: a lid that swings clear, the same hinge turned the wrong way, and a pose.
#[test]
fn joints_check_the_range_of_motion() {
    let src = "part box material PLA {\n  body = box(60, 40, h: 30)\n  hollow = shell body.top 2\n}\npart lid material PLA {\n  plate = box(60, 40, h: 3) on box.body.top\n}\nassembly {\n  lid hinge -x at {y: 20, z: 33} range [0, 110]\n}\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("moves freely") && !r.contains("W0570"), "{r}");
    let j = &m.joints[0];
    // At 90 degrees the lid's front edge (y = -20) stands straight up above the hinge.
    let p = j.pose(90.0).to_world(ploceus_geom::v3(0.0, -20.0, 33.0));
    assert!((p - ploceus_geom::v3(0.0, 20.0, 73.0)).length() < 1e-9, "{p:?}");
    let bad = src.replace("hinge -x", "hinge +x");
    let m = evaluate(&bad);
    let r = ploceus_eval::digest(&m, &bad, "t.weave");
    assert!(r.contains("W0570") && r.contains("runs into `box`"), "{r}");
}

/// `fit` cuts the shape of another part grown by a clearance, where that part is.
#[test]
fn fit_makes_a_cavity_with_clearance() {
    let src = "part phone reference {\n  body = box(70, 9, h: 140) at {x: 0, y: 0, z: 10}\n}\npart stand material PLA {\n  base = box(90, 30, h: 40)\n  slot = cut fit(phone, 0.5)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0);
    let v = ploceus_kernel::mass_props(m.parts[1].body.as_ref().unwrap()).volume;
    let expect = 90.0 * 30.0 * 40.0 - 71.0 * 10.0 * 30.5;
    assert!((v - expect).abs() < 1e-6 * expect, "{v} vs {expect}");
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("0.5 mm at the closest"), "{r}");
}

/// Hardware lines: counts against holes, screw length against the material.
#[test]
fn hardware_counts_and_screw_lengths() {
    let src = "part box material PLA {\n  body = box(60, 40, h: 25)\n  hollow = shell body.top 2\n  posts = add cylinder(d: 7, h: 23) on hollow.floor at corners(48, 28)\n  pilot = cut hole(M3 tap, depth: 10) on posts.top\n}\npart lid material PLA {\n  plate = box(60, 40, h: 3) on box.body.top\n  screws = cut hole(M3 countersunk) on plate.top at corners(48, 28) through\n}\nhardware M3x16 countersunk x4 at lid.screws\nhardware M3x8 countersunk x6 at lid.screws\nhardware M3x12 countersunk x4 at lid.screws\n";
    let m = evaluate(src);
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("M3x16 countersunk screws are 3 mm too long"), "{r}");
    assert!(r.contains("6x M3x8 countersunk, but `lid.screws` has 4 places"), "{r}");
    assert!(r.contains("M3x8 countersunk screws bite only 5 mm"), "{r}");
    assert!(!r.contains("M3x12 countersunk screws"), "{r}");
    assert!(r.contains("bill of materials: make box"), "{r}");
}

/// Constrained sketches: solved points feed `polygon`; leftover freedom and conflicts are reported.
#[test]
fn sketches_solve_constraints() {
    let src = "param width = 60\nsketch side {\n  a = point(0, 0, fixed)\n  b = point(55, 0)\n  c = point(62, 22)\n  d = point(25, 38)\n  e = point(0, 41)\n  horizontal(a, b)\n  length(a, b, width)\n  vertical(b, c)\n  length(b, c, 20)\n  vertical(e, a)\n  horizontal(d, e)\n  length(e, a, 40)\n  angle(c, d, 135)\n  outline(a, b, c, d, e)\n}\npart bracket material PLA {\n  body = polygon(side, h: 4)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0);
    let v = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume;
    let area = 60.0 * 40.0 - 0.5 * 20.0 * 20.0;
    assert!((v - area * 4.0).abs() < 1e-6, "{v}");
    let r = ploceus_eval::digest(&m, src, "t.weave");
    assert!(r.contains("fully constrained"), "{r}");
    let loose = src.replace("  angle(c, d, 135)\n", "");
    let r = ploceus_eval::digest(&evaluate(&loose), &loose, "t.weave");
    assert!(r.contains("W0590") && r.contains("`d` can still move"), "{r}");
    let clash = src.replace("  vertical(e, a)\n", "  vertical(e, a)\n  dx(a, b, 50)\n");
    let r = ploceus_eval::digest(&evaluate(&clash), &clash, "t.weave");
    assert!(r.contains("E0595") && r.contains("dx(a, b, 50)"), "{r}");
}

/// A ring round a pin fused at both ends cannot be put on; a loose pin can be pushed out.
#[test]
fn locked_parts_are_reported() {
    let base = "part frame material PLA {\n  base = box(40, 20, h: 4)\n  posts = add box(4, 20, h: 20) at [{x: -18, y: 0, z: 4}, {x: 18, y: 0, z: 4}]\n  pin = add cylinder(d: 5, h: 32) at {x: -16, y: 0, z: 14} along +x\n}\npart ring material PLA {\n  body = tube(od: 12, id: 6, h: 10) at {x: -5, y: 0, z: 14} along +x\n}\n";
    let r = ploceus_eval::digest(&evaluate(base), base, "t.weave");
    assert!(r.contains("W0577") && r.contains("locked together"), "{r}");
    let loose = base.replace("  pin = add cylinder(d: 5, h: 32) at {x: -16, y: 0, z: 14} along +x\n", "");
    let r = ploceus_eval::digest(&evaluate(&loose), &loose, "t.weave");
    assert!(!r.contains("W0577"), "{r}");
}

/// Walls thinner than two nozzle lines are reported with where they are; `min_wall` measures
/// on the exact surfaces; other measures feed `check` lines.
#[test]
fn thin_walls_and_measures() {
    let cup = |d_in: f64| format!("part cup material PLA {{\n  body = cylinder(d: 60, h: 80)\n  cavity = cut cylinder(d: {d_in}, depth: 78) on body.top\n}}\ncheck min_wall(cup) >= 1.2\ncheck volume(cup.cavity) >= 150 ml\ncheck height(cup) <= 100\n");
    let thin = cup(59.0);
    let m = evaluate(&thin);
    let r = ploceus_eval::digest(&m, &thin, "t.weave");
    assert!(r.contains("W0530") && r.contains("0.5 mm thick between `body.side` and `cavity.side`"), "{r}");
    assert_eq!(m.checks[0].pass, Some(false), "{:?}", m.checks[0]);
    assert!(m.checks[0].detail.contains("is 0.5 mm"), "{:?}", m.checks[0]);
    // 59 mm across, 78 deep: 213.25 ml.
    assert_eq!(m.checks[1].pass, Some(true));
    assert!(m.checks[1].detail.contains(&format!("({} ml)", ((PI * 29.5 * 29.5 * 78.0) / 100.0).round() / 10.0)), "{:?}", m.checks[1]);
    assert_eq!(m.checks[2].pass, Some(true));
    let ok = cup(56.0);
    let m = evaluate(&ok);
    let r = ploceus_eval::digest(&m, &ok, "t.weave");
    assert!(!r.contains("W0530"), "{r}");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
    // Two blocks 3 mm apart.
    let g = "part a material PLA {\n  b = box(10, 10, h: 10)\n}\npart c material PLA {\n  b = box(10, 10, h: 10) at {x: 13, y: 0, z: 0}\n}\ncheck gap(a, c) >= 2.9\n";
    let m = evaluate(g);
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks[0]);
    assert!(m.checks[0].detail.contains("is 3 mm"), "{:?}", m.checks[0]);
}

/// Threads on two parts that share an axis: pitches, kinds and clearance are checked.
#[test]
fn mating_threads_are_checked() {
    let jar = |lid: &str| format!("part jar material PLA {{\n  body = cylinder(d: 30, h: 20)\n  neck = add thread(d: 20, pitch: 2.5, l: 8, real: true) on body.top\n}}\npart lid material PLA {{\n  cap = cylinder(d: 30, h: 10) at {{x: 0, y: 0, z: 20}}\n  tap = cut {lid} on cap.bottom\n}}\n");
    let r = |src: &str| ploceus_eval::digest(&evaluate(src), src, "t.weave");
    let pitch = jar("thread(d: 20.6, pitch: 2, depth: 8, real: true)");
    assert!(r(&pitch).contains("W0531") && r(&pitch).contains("different pitches"), "{}", r(&pitch));
    let cosmetic = jar("thread(d: 20.6, pitch: 2.5, depth: 8)");
    assert!(r(&cosmetic).contains("W0531") && r(&cosmetic).contains("`lid.tap` is cosmetic"), "{}", r(&cosmetic));
    let tight = jar("thread(d: 20.1, pitch: 2.5, depth: 8, real: true)");
    assert!(r(&tight).contains("W0532") && r(&tight).contains("bind or fuse"), "{}", r(&tight));
    let good = jar("thread(d: 20.6, pitch: 2.5, depth: 8, real: true)");
    let rg = r(&good);
    assert!(!rg.contains("W053") && rg.contains("screw together: 0.6 mm clearance"), "{rg}");
}

#[test]
fn tipping_and_standing_water() {
    // A 50 x 30 x 6 well holds 9 ml; tipping a 60 x 40 block about its long edge.
    let tray = "part tray material PLA {\n  base = box(60, 40, 10)\n  well = cut pocket(inset: 5, depth: 6) on base.top\n}\ncheck water_held(tray) <= 1 ml\ncheck tip_angle(tray) >= 20 deg\n";
    let m = evaluate(tray);
    assert_eq!(m.checks[0].pass, Some(false), "{:?}", m.checks[0]);
    // Sampled on a grid of 0.4 mm cells: the area to within a row of cells round the edge.
    let held: f64 = m.checks[0].detail.split(" is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|v| v.parse().ok()).unwrap();
    assert!((held - 9000.0).abs() < 9000.0 * 0.03 && m.checks[0].detail.contains("up to 6 mm deep"), "{:?}", m.checks[0]);
    assert_eq!(m.checks[1].pass, Some(true), "{:?}", m.checks[1]);
    // Under a lid nothing falls in: no standing-water fact for the tray.
    let open_src = "design dish_tray\npart tray material PLA {\n  base = box(60, 40, 10)\n  well = cut pocket(inset: 5, depth: 6) on base.top\n}\n";
    let lid_src = format!("{open_src}part lid material PLA {{\n  top = box(60, 40, 2) at {{x: 0, y: 0, z: 10}}\n}}\n");
    let open_d = ploceus_eval::digest(&evaluate(open_src), open_src, "t.weave");
    let lid_d = ploceus_eval::digest(&evaluate(&lid_src), &lid_src, "t.weave");
    assert!(open_d.contains("ml of water (") && !lid_d.contains("ml of water ("), "{open_d}\n{lid_d}");
    // Slots through a base flat on the counter keep their water; a raised base with a way out drains.
    let dish = |under: &str| format!("part dish material PLA {{\n  base = box(60, 40, 10)\n  well = cut pocket(inset: 5, depth: 6) on base.top\n  slots = cut slot(30, 4) through on well.floor at {{x: 0, y: -10}}, {{x: 0, y: 0}}, {{x: 0, y: 10}}\n{under}}}\ncheck water_held(dish) <= 1 ml\n");
    let flat = evaluate(&dish(""));
    assert_eq!(flat.checks[0].pass, Some(false), "{:?}", flat.checks[0]);
    let raised = evaluate(&dish("  under = cut pocket(inset: 8, depth: 3) on base.bottom\n  vent = cut box(10, 60, 3) at {x: 0, y: 0, z: 0}\n"));
    assert_eq!(raised.checks[0].pass, Some(true), "{:?}", raised.checks[0]);
    // A drain through the wall at the well's floor, roofed over by the wall above it: the
    // water runs out under the roof; one that stops short of the floor leaves what is below it.
    let drain = |z: &str| format!("part dish material PLA {{\n  base = box(60, 40, 10)\n  well = cut pocket(inset: 5, depth: 6) on base.top\n  drain = cut box(12, 8, 3) at {{x: 27, y: 0, z: {z}}}\n}}\ncheck water_held(dish) <= 1 ml\n");
    let level = evaluate(&drain("4"));
    assert_eq!(level.checks[0].pass, Some(true), "{:?}", level.checks[0]);
    let high = evaluate(&drain("6"));
    assert!(high.checks[0].pass == Some(false) && high.checks[0].detail.contains("up to 2 mm deep"), "{:?}", high.checks[0]);
    // A pipe stands open at both ends: the counter is no floor to it, narrow as it may be inside.
    let pipe = "part pipe material PETG {\n  low = cylinder(d: 50, h: 30)\n  high = add cylinder(d: 40, h: 40) on low.top\n  wide = cut cylinder(d: 44, h: 26) at {x: 0, y: 0, z: 0}\n  bore = cut cylinder(d: 30, h: 70) at {x: 0, y: 0, z: 0}\n  seat = cut cylinder(d: 34, h: 30) at {x: 0, y: 0, z: 40}\n}\ncheck water_held(pipe) <= 0.01 ml\ncheck water_left(pipe) <= 0.5 ml\n";
    let m = evaluate(pipe);
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks[0]);
    assert!(!ploceus_eval::digest(&m, pipe, "t.weave").contains("ml of water ("));
    // A wall-backed phone stand: the phone leans its weight back over the footprint's edge.
    // Exact: centre of mass of a lone 80 x 70 x 5 plate is over its middle, 2.5 mm up.
    let plate = evaluate("part p material PLA {\n  b = box(80, 70, 5)\n}\ncheck tip_angle(p) >= 80 deg\n");
    let want = (35.0f64).atan2(2.5).to_degrees();
    assert!(plate.checks[0].detail.contains(&format!("is {} deg", (want * 10.0).round() / 10.0)), "{:?} want {want}", plate.checks[0]);
    let off = evaluate("part p material PLA {\n  b = box(10, 10, 10)\n  arm = add box(60, 10, 4) at {x: 35, y: 0, z: 6}\n}\ncheck tip_angle(p) >= 0 deg\n");
    assert_eq!(off.checks[0].pass, Some(false), "{:?}", off.checks[0]);
    assert!(off.checks[0].detail.contains("falls over"), "{:?}", off.checks[0]);
}

/// A loft from a sharp-cornered rect to a rounded one: at its bottom corners the side between
/// the flat sides is a cone with its tip at the corner. Both that outline and one with rounded
/// corners round. (A rect to a circle, curved sides creased at the corners, rounds too:
/// `loft_outline_with_sharp_corners_meets_in_mitres`.)
#[test]
fn a_loft_from_a_sharp_outline_to_a_rounded_one_rounds() {
    let src = "part a material PLA {\n  b = loft(rect(60, 40), rect(40, 30, r: 10), h: 25)\n  f = fillet b.bottom.edges 2\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    // (Its edges' own cross-sections taken along them come to 355 mm³, the corners' overlap in it.)
    let took = m.parts[0].features[0].volume.unwrap() - m.parts[0].features[1].volume.unwrap();
    assert!((took - 339.6).abs() < 0.5, "{took}");
    let src = "part a material PLA {\n  b = loft(rect(60, 40, r: 6), rect(40, 30, r: 10), h: 25)\n  f = fillet b.bottom.edges 2\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
}

/// A block flush with the tangent line of a body's rounded corner leaves a slot of no width there:
/// no round runs into it. The error names the corner, and neither a size nor a boolean failure.
#[test]
fn fillet_into_a_slot_that_closes_to_nothing_says_so() {
    let src = "part a material PLA {\n  body = rounded_box(140, 50, 90, r: 6)\n  ledge = add box(140, 30, 34) on body.side(-y) at {z: 15}\n  foot = fillet body.bottom.edges 1.5\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 1, "{r}");
    assert!(r.contains("E0904") && r.contains("sharp corner between curved side faces") && r.contains("where `body` and `ledge` meet"), "{r}");
}

/// A round smaller than the facets beside it are true to is no thin wall between the two faces it
/// runs into.
#[test]
fn a_tiny_round_on_a_curved_outline_is_no_thin_wall() {
    for r in ["0.05", "0.1", "0.15"] {
        let src = format!("part p material PLA {{\n  body = spline([20, 0], [0, 14], [-20, 0], [0, -14], h: 4)\n  soft = fillet body.top.edges {r}\n}}\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    }
}

/// `fillet <edges> a..b along x`: the size follows position, from a at the edges' lowest x to b
/// at their highest, round a whole closed outline. Rounding part of the outline at one size and
/// the rest at another instead leaves a step, which is a warning (W0533) pointing at this form.
#[test]
fn fillet_size_along_a_direction() {
    let dish = "part dish material PLA {\n  body = loft(rect(110, 80, r: 14), rect(104, 74, r: 36), h: 25)\n";
    let src = format!("{dish}  rim = fillet body.top.edges 1..4 along x\n  soft = fillet outside 1\n}}\n");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert_eq!(m.diags.len(), 0, "{r}");
    assert_eq!(m.parts[0].features[1].summary, "fillet 1..4 along x on 8 edges");
    let back = format!("{dish}  rim = fillet body.top.edges 4..1 along -x\n}}\n");
    let mb = evaluate(&back);
    close(mb.parts[0].features[1].volume.unwrap(), m.parts[0].features[1].volume.unwrap());

    let steps = format!("{dish}  taper = fillet edges(body.top, [body.side(-y), body.side(+y)]) 1..4\n  rest = fillet body.top.edges 1\n}}\n");
    let m = evaluate(&steps);
    let r = rendered(&m, &steps);
    assert_eq!(m.errors(), 0, "{r}");
    assert!(r.contains("W0533") && r.contains("`rest` meets `taper` in a visible step at 2 ends") && r.contains("along x"), "{r}");

    let hole = "part p material PLA {\n  body = box(80, 60, h: 20)\n  pocket = cut box(40, 30, h: 8) on body.top\n  r = fillet edges(body.top, pocket) 0.5..2 along x\n}\n";
    let m = evaluate(hole);
    let r = rendered(&m, hole);
    assert_eq!(m.errors(), 0, "{r}");
    // A plain range there steps at every corner (each edge runs lo..hi on its own): refused,
    // pointing at a rounded rim and `along`.
    let plain = hole.replace(" along x", "");
    let m = evaluate(&plain);
    let r = rendered(&m, &plain);
    assert!(m.errors() == 1 && r.contains("changes along its edges") && r.contains("0.5..2 along x"), "{r}");
    for (bad, says) in [("1 along x", "has one size"), ("1..4 along z", "lie level across it"), ("1..4 along 3", "takes a direction")] {
        let src = format!("{dish}  rim = fillet body.top.edges {bad}\n}}\n");
        let m = evaluate(&src);
        let r = rendered(&m, &src);
        assert!(m.errors() == 1 && r.contains(says), "{bad}: {r}");
    }
}

/// A blind cut that breaks into a boss added on its own warns (W0517); one that stops at a
/// feature's face, or comes out through the end of a hub, does not. `through wall` stops at
/// the wall even where part of the hole runs along the floor.
#[test]
fn cuts_into_added_features_and_through_wall() {
    let src = "part box material PLA {\n  body = rounded_box(size(80, 60), h: 20, r: 3)\n  cavity = cut pocket(inset: 2, depth: 18) on body.top\n  bosses = add cylinder(d: 6, h: 18) on cavity.floor at [{x: -33, y: -24.5}, {x: 33, y: 24.5}]\n  nick = cut hole(d: 8, depth: 3) on body.side(-y) at {x: -31, z: 10}\n  clear = cut hole(d: 6, depth: 2) on body.side(-y) at {x: 0, z: 10}\n  low = cut hole(d: 12) on body.side(-x) at {z: 6.8} through wall\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(r.matches("W0517").count(), 1, "{r}");
    assert!(r.contains("`nick` cuts into `bosses`"), "{r}");
    // Only the -x wall: x -40..-37.75 plus the margin, not the whole box.
    let low = m.parts[0].features.iter().find(|f| f.name == "low").unwrap();
    let (lo, hi) = low.extent.unwrap();
    assert!(lo.x < -39.9 && hi.x < -37.0, "{lo:?} {hi:?}");

    // Material added over an opening cut earlier warns (W0518); a lip that carries a hole on
    // does not.
    let tab = "part box material PLA {\n  body = rounded_box(size(80, 60), h: 20, r: 3)\n  cavity = cut pocket(inset: 2, depth: 18) on body.top\n  cable = cut hole(d: 12) on body.side(-x) at {z: 8} through wall\n  tab = add box(20, 4, h: 12) on body.side(-x) at {z: 2}\n  port = cut hole(d: 12) on body.side(+x) at {z: 10} through wall\n  lip = add tube(od: 16, id: 12, h: 3) on body.side(+x) at {z: 10}\n}\n";
    let m = evaluate(tab);
    let r = rendered(&m, tab);
    assert_eq!(r.matches("warning[W0518]").count(), 1, "{r}");
    assert!(r.contains("`tab` covers part of the opening of `cable`"), "{r}");

    let pulley = "part pulley material PLA {\n  body = cylinder(d: 40, h: 10)\n  hub = add cylinder(d: 16, h: 6) on body.top\n  shaft = cut hole(d: 5, depth: 16) on body.bottom\n}\n";
    let m = evaluate(pulley);
    assert!(!rendered(&m, pulley).contains("W0517"));
}

/// A box's top outline rounded from 1 to 4 along x meets at its corners in mitres whose
/// crease the mesh follows with long thin facets; those lean off their faces, and a wall
/// measured straight in from them ran into the round beside (a false W0530). Walls are
/// measured along the faces' own normals.
#[test]
fn no_thin_wall_at_the_mitres_of_a_varying_round() {
    let src = "part p material PLA {\n  body = box(60, 40, h: 20)\n  taper = fillet body.top.edges 1..4 along x\n}\n";
    let m = evaluate(src);
    assert_eq!(m.diags.len(), 0, "{}", rendered(&m, src));
}

/// `fillet <face> full`: a rib's top becomes a half round of half its width, a slot's ends
/// round ends; anything else is refused with a reason.
#[test]
fn full_round_of_a_face() {
    let rib = "part p material PLA {\n  body = box(60, 40, h: 6)\n  rib = add box(50, 4, h: 10) on body.top\n";
    let src = format!("{rib}  soft = fillet rib.top full\n  edge = fillet outside 1\n}}\n");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert_eq!(m.diags.len(), 0, "{r}");
    assert_eq!(m.parts[0].features[2].summary, "fillet full, radius 2, on 1 face");
    let fs = &m.parts[0].features;
    close(fs[2].volume.unwrap() - fs[1].volume.unwrap(), -50.0 * (4.0 * 2.0 - std::f64::consts::PI * 2.0));

    let slot = "part p material PLA {\n  body = box(60, 40, h: 10)\n  slot = cut box(30, 8, h: 5) on body.top\n  ends = fillet [slot.side(+x), slot.side(-x)] full\n}\n";
    let m = evaluate(slot);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, slot));
    let fs = &m.parts[0].features;
    close(fs[2].volume.unwrap() - fs[1].volume.unwrap(), 2.0 * 5.0 * (8.0 * 4.0 - std::f64::consts::PI * 8.0));

    for (bad, says) in [
        ("chamfer rib.top full", "has no `full` form"),
        ("fillet rib.top.edges full", "takes the faces to round away"),
        ("fillet rib.top full along x", "takes no `along`"),
        ("fillet body.top full", "four straight sides"),
        ("fillet rib.side(+y) full", "one rises and one falls"),
    ] {
        let src = format!("{rib}  soft = {bad}\n}}\n");
        let m = evaluate(&src);
        let r = rendered(&m, &src);
        assert!(m.errors() == 1 && r.contains("E0544") && r.contains(says), "{bad}: {r}");
    }
}

/// A loft from a square to a circle: its square end turns sharp corners between curved
/// sides. That outline, picked on its own, rounds with the rounds meeting in a mitre at each
/// corner; the mirror image rounds the same.
#[test]
fn loft_outline_with_sharp_corners_meets_in_mitres() {
    let up = "part p material PLA {\n  body = loft(rect(40, 40), circle(d: 30), h: 25)\n  r = fillet body.bottom.edges 2\n}\n";
    let down = "part p material PLA {\n  body = loft(circle(d: 30), rect(40, 40), h: 25)\n  r = fillet body.top.edges 2\n}\n";
    let (a, b) = (evaluate(up), evaluate(down));
    assert_eq!(a.diags.len(), 0, "{}", rendered(&a, up));
    assert_eq!(b.diags.len(), 0, "{}", rendered(&b, down));
    assert_eq!(a.parts[0].features[1].summary, "fillet 2 on 4 edges (takes the part's overall size from 40 to 39.12 mm in x, 40 to 39.12 mm in y)");
    close(a.parts[0].features[1].volume.unwrap(), b.parts[0].features[1].volume.unwrap());
}

#[test]
fn feature_dimensions_measure_the_cut_instead_of_its_parent() {
    let src = "part p material PLA {
  stock = box(100, 60, h: 30)
  well = cut box(20, 12, depth: 8) on stock.top
}
check width(p) >= 99
check width(p.well) >= 21
check width(p.well) >= 20
check depth(p.well) <= 12
check height(p.well) <= 8
check bottom(p.well) >= 22
check top(p.well) >= 30
check width(p.missing) >= 1
";
    let m = evaluate(src);
    assert_eq!(m.checks.iter().map(|c| c.pass).collect::<Vec<_>>(),
        [Some(true), Some(false), Some(true), Some(true), Some(true), Some(true), Some(true), None],
        "{}", ploceus_eval::digest(&m, src, "dimensions.weave"));
}

/// Two mirror-image plates leaning through each other: where their outline turns back, their
/// walls touch at a point that four branches of the crossing run out from.
#[test]
fn plates_that_mirror_each_other_join_where_their_walls_touch() {
    let at = |y: f64| {
        let src = "let lean = 16
let membrane(s, h) = polygon([s*-9, 0], spline([s*-11, 18]), [s*-6, 36], spline([s*12, 47]), [s*34, 51], spline([s*25.5, 41]), [s*25, 31], spline([s*17.5, 24.5]), [s*17, 17], spline([s*12.5, 9]), [s*12, 0], h: h)
part a material PLA {
  wing_out = membrane(-1, h: 2.8) at {x: -3, y: 0, z: 0} along [-cos(lean), 0, sin(lean)]
  wing_in  = add membrane(1, h: 2.8) at {x: 3, y: 0, z: 0} along [cos(lean), 0, sin(lean)]
}\n".replace("{x: 3, y: 0,", &format!("{{x: 3, y: {y},"));
        let m = evaluate(&src);
        assert_eq!(m.diags.len(), 0, "{}", rendered(&m, &src));
        volume(&m, "a")
    };
    let (exact, nudged) = (at(0.0), at(0.01));
    assert!((exact - nudged).abs() < 0.3, "{exact} {nudged}");
}

/// A toe whose round end crosses the dish's wall for 0.0005 mm, between the chords its outline
/// is walked by and the outline itself.
#[test]
fn a_toe_joins_where_its_end_only_just_meets_the_wall() {
    let src = "param R = 75
param H = 52
part bowl material PLA {
  dish = revolve(polygon([0, 0], [R-28, 0], spline([R-15.5, 14], [R-3, 30]), [R+8, H-2], [R+7, H], [R-7, H], [R-8, H-2], spline([R-8, 30], [R-19, 13]), [R-34, 4], [0, 4]))
  for i, a in [203] {
    leg_in[i]  = add loft(circle(d: 10), circle(d: 9), circle(d: 7), circle(d: 8.5), along: spline([(R-4)*cos(a-5), (R-4)*sin(a-5), H+7], [(R-9)*cos(a-4), (R-9)*sin(a-4), H-2], [(R-9.5)*cos(a+3), (R-9.5)*sin(a+3), H-17])) at {x: 0, y: 0, z: 0}
    for k in 1..3 {
      let c = a + 3 + (k-2)*3
      let e = a + 5 + (k-2)*6
      toe_in[i*10+k] = add loft(circle(d: 5.5), circle(d: 4.5), circle(d: 1.2), along: spline([(R-9.5)*cos(c), (R-9.5)*sin(c), H-14], [(R-9.5)*cos(e), (R-9.5)*sin(e), H-20], [(R-10)*cos(e), (R-10)*sin(e), H-27])) at {x: 0, y: 0, z: 0}
    }
  }
}\n";
    let m = evaluate(src);
    assert_eq!(m.diags.iter().filter(|d| d.code.starts_with("E05")).count(), 0, "{}", rendered(&m, src));
}

/// A loft whose fitted outline lies on an ellipsoid's widest section weaves in and out of it by
/// 1e-6 mm, and leaves lens-shaped faces between its two edges there. One edge of a lens stops
/// 8e-6 mm short of the vertex both end at; the mesh closes at that tip all the same.
#[test]
fn lenses_between_a_fitted_outline_and_the_section_it_lies_on_mesh_closed() {
    for x in [0.0, 0.05] {
        let src = format!("part a material PLA {{\n  head = ellipsoid(68, 38, h: 33) at {{x: 0, y: 0, z: 0}}\n  rump = add loft(ellipse(38, 33), ellipse(26, 22), h: 43) at {{x: {x}, y: 0, z: 0}} along +x\n}}\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let mesh = ploceus_kernel::tessellate(m.parts[0].body.as_ref().expect("body"), &ploceus_kernel::MeshParams::default());
        assert!(mesh.is_watertight(), "at x = {x}: {} sides of the mesh are open", mesh.open_edges().len());
    }
}

/// A stake with a head no offset is built for (a cone's point), fitted into a block round its
/// foot: only the stretch near the block has to grow.
#[test]
fn a_fit_grows_the_other_part_only_near_this_one() {
    let src = |head: &str| format!("part stake material PLA {{\n  body = cylinder(d: 8, h: 60)\n{head}}}\npart block material PLA {{\n  body = box(30, 30, h: 12)\n  seat = cut fit(stake, 0.2)\n}}\n");
    let with = evaluate(&src("  leaf = add polygon([3, 40], spline([12, 44], [24, 41]), [30, 47], spline([22, 52], [12, 50]), h: 2) at {x: 0, y: 1, z: 0} along -y\n  vein = cut stroke([6, 44], [14, 47], [26, 46.5], w: 0.7, r: 20, h: 20) at {x: 0, y: -0.4, z: 0} along -y\n"));
    assert_eq!(with.errors(), 0, "{}", rendered(&with, ""));
    let v = |m: &ploceus_eval::Model| ploceus_kernel::mass_props(m.parts[1].body.as_ref().unwrap()).volume;
    let want = 30.0 * 30.0 * 12.0 - std::f64::consts::PI * 4.2 * 4.2 * 12.0;
    assert!((v(&with) - want).abs() < 1e-3 * want, "{} {want}", v(&with));
}

