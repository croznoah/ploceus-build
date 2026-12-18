//! End to end: source text -> exact parts, digest and located diagnostics.

use panda_eval::{Model, Status, evaluate};
use std::f64::consts::PI;

fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    panda_kernel::mass_props(p.body.as_ref().expect("body")).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.panda")).collect()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{a} != {b}");
}
fn rr_area(w: f64, d: f64, r: f64) -> f64 {
    w * d - (4.0 - PI) * r * r
}

#[test]
fn sensor_box_builds_exactly() {
    let src = include_str!("../../../examples/sensor_box.panda");
    let m = evaluate(src);
    assert_eq!(m.diags.len(), 0, "{}", rendered(&m, src));
    // Box: rounded box, pocket, 4 posts, 4 blind pilots, a cable slot through one wall, a centre hole.
    let body = rr_area(50.0, 40.0, 3.0) * 18.0;
    let cavity = rr_area(46.0, 36.0, 1.0) * 16.0;
    let posts = 4.0 * PI * 9.0 * 4.0;
    let pilots = 4.0 * PI * 0.8 * 0.8 * 5.0;
    let slot = (5.0 * 5.0 + PI * 2.5 * 2.5) * 2.0; // 10 x 5 stadium through a 2 mm wall
    let mount = PI * 1.7 * 1.7 * 2.0;
    close(volume(&m, "box"), body - cavity + posts - pilots - slot - mount);
    let lid = rr_area(50.0, 40.0, 3.0) * 2.0 - 4.0 * PI * 1.2 * 1.2 * 2.0 - 200.0 * 2.0;
    close(volume(&m, "lid"), lid);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)));
    let d = panda_eval::digest(&m, src, "sensor_box.panda");
    assert!(d.contains("posts   cylinder d6 h4 on cavity.floor x4"), "{d}");
}

#[test]
fn typos_get_fixes() {
    let src = "part p {\n  a = box(20, 10, h: 5)\n  b = add cylinder(dia: 4, h: 3) on a.top\n  c = cut hole(d: 2, depth: 1) on a.topp\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`cylinder` has no argument `dia`") && r.contains("did you mean `d:`?"), "{r}");
    assert!(r.contains("`a` has no face `topp`") && r.contains("did you mean `a.top`?"), "{r}");
    assert!(r.contains("t.panda:3:"), "{r}");
}

#[test]
fn failures_cascade_and_the_rest_still_builds() {
    let src = "part p {\n  a = box(20, 10, h: 5)\n  b = add widget(3) on a.top\n  c = cut hole(d: 2, depth: 1) on b.top\n  d = cut hole(d: 2, depth: 1) on a.top at {x: 6}\n}\n";
    let m = evaluate(src);
    let p = &m.parts[0];
    let st: Vec<&Status> = p.features.iter().map(|f| &f.status).collect();
    assert_eq!(st, [&Status::Ok, &Status::Failed, &Status::Skipped("b".into()), &Status::Ok]);
    assert_eq!(m.errors(), 1, "only the root cause is reported:\n{}", rendered(&m, src));
    close(volume(&m, "p"), 1000.0 - PI * 1.0);
}

#[test]
fn units_and_dimensions() {
    let src = "param h = 1 cm\npart p {\n  a = box(2 cm, 10 mm, h: h)\n}\nlet bad = 5 mm + 30 deg\n";
    let m = evaluate(src);
    close(volume(&m, "p"), 20.0 * 10.0 * 10.0);
    let r = rendered(&m, src);
    assert!(r.contains("cannot use `+` on a length and an angle"), "{r}");
}

#[test]
fn missing_height_and_missed_cuts_are_reported() {
    let src = "part p {\n  a = box(20, 10)\n}\npart q {\n  a = box(20, 10, h: 5)\n  b = cut hole(d: 2, depth: 3) on a.top at {x: 50}\n}\n";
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
    let src = "part p {\n  a = box(40, 40, h: 20)\n  c = cut pocket(inset: 3, depth: 17) on a.top\n  w = cut box(6, 4) on a.side(+x) at {z: 10} through wall\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    close(volume(&m, "p"), 40.0 * 40.0 * 20.0 - 34.0 * 34.0 * 17.0 - 6.0 * 4.0 * 3.0);
}

#[test]
fn rows_and_grids_of_points() {
    let src = "part rail {\n  bar = box(120, 20, h: 6)\n  holes = cut hole(d: 4) on bar.top at row(6, 20) through\n  dots = cut hole(d: 2, depth: 1) on bar.bottom at grid(5, 2, 10, 8)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.diags.len(), 0, "{}", rendered(&m, src));
    close(volume(&m, "rail"), 14400.0 - 6.0 * PI * 4.0 * 6.0 - 10.0 * PI);
    let d = panda_eval::digest(&m, src, "t.panda");
    assert!(d.contains("x6") && d.contains("x10"), "{d}");
}

#[test]
fn bottom_of_an_added_feature_points_to_its_top() {
    let src = "part p {\n  base = box(20, 20, h: 3)\n  boss = add cylinder(d: 8, h: 4) on base.bottom\n  tip = add cylinder(d: 4, h: 2) on boss.bottom\n  side = cut hole(d: 2, depth: 1) on base.side(+y)\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`boss.bottom` is the face `boss` stands on") && r.contains("`boss.top` is its far end"), "{r}");
    let d = panda_eval::digest(&m, src, "t.panda");
    assert!(d.contains("on base.side(+y)"), "the + of a direction is printed: {d}");
}
