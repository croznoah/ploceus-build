//! Diamond knurling on round faces (cylinders and cones): two hands of helical grooves,
//! built exact (flat-faced grooves within 0.02 mm of the helix) and checked against the
//! volume the grooves must take out, the counts and the clean, sliver-free solid.

use ploceus_eval::{Model, evaluate};
use std::f64::consts::PI;

fn part<'a>(m: &'a Model, name: &str) -> &'a ploceus_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).expect("part")
}
fn volume(m: &Model, name: &str) -> f64 {
    ploceus_kernel::mass_props(part(m, name).body.as_ref().expect("body")).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn summary<'a>(m: &'a Model, p: &str, f: &str) -> &'a str {
    &part(m, p).features.iter().find(|x| x.name == f).expect("feature").summary
}
/// No errors or warnings, and every solid valid with no problems at all (no slivers where
/// the two hands cross).
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error && d.severity != ploceus_lang::Severity::Warning), "{}", rendered(&m, src));
    for p in &m.parts {
        if let Some(b) = &p.body {
            let r = ploceus_kernel::validate(b);
            assert!(r.is_clean(), "{}: {:?}", p.name, r.problems);
        }
    }
    m
}

#[test]
fn a_diamond_knurl_round_a_knob_builds() {
    // The line that was refused (E0664 "diamond on a round face").
    let src = "part p material PLA {\n  rod = cylinder(d: 30, h: 20)\n  grip = cut knurl(pitch: 2, depth: 0.5, angle: 30 deg) on rod.side\n}\n";
    let m = clean(src);
    let s = summary(&m, "p", "grip");
    assert!(s.contains("40 each way") && s.contains("80 grooves"), "{s}");
    let full = PI * 15.0 * 15.0 * 20.0;
    let removed = full - volume(&m, "p");
    // Each hand: 40 grooves along the helix (20 / cos 30 deg long), each taking about
    // depth^2 per unit length; the hands share what they cross, so between one hand and two.
    let one = 40.0 * 20.0 / (30f64.to_radians().cos()) * 0.25;
    assert!(removed > 0.9 * one && removed < 2.0 * one, "{removed} vs {one}: {s}");
    // The knurl stays within the face: the depth in, nothing past the ends.
    let (lo, hi) = part(&m, "p").body.as_ref().unwrap().bounds().unwrap();
    assert!((hi.z - 20.0).abs() < 1e-9 && lo.z.abs() < 1e-9, "{lo:?} {hi:?}");
    assert!(hi.x <= 15.0 + 1e-6 && hi.x > 14.9, "{hi:?}");
}

#[test]
fn the_grooves_each_way_are_as_many_as_fit_the_pitch() {
    // pi d cos(angle) / pitch grooves each way, the pitch measured square to the grooves.
    let src = "part p material PLA {\n  rod = cylinder(d: 20, h: 12)\n  grip = cut knurl(pitch: 2.2, depth: 0.4, angle: 30 deg) on rod.side\n}\n";
    let m = clean(src);
    let s = summary(&m, "p", "grip");
    let n = (PI * 20.0 * 30f64.to_radians().cos() / 2.2).floor() as usize;
    assert!(s.contains(&format!("{n} each way")) && s.contains(&format!("{} grooves", 2 * n)), "{s}");
}

#[test]
fn a_d_shaft_knob_keeps_its_flat() {
    // A knob cut flat on one side: the grooves stop where the round face does.
    let src = "part knob material PLA {\n  body = cylinder(d: 30, h: 16)\n  bore = cut hole(d: 6.2, flat: 4.6, depth: 13) on body.bottom\n  flat = cut box(40, 10, h: 16) at {y: 17}\n  grip = cut knurl(pitch: 2, depth: 0.6, angle: 30 deg) on body.side\n}\n";
    let m = clean(src);
    let (_, hi) = part(&m, "knob").body.as_ref().unwrap().bounds().unwrap();
    assert!((hi.y - 12.0).abs() < 1e-6, "the flat is untouched: {hi:?}");
}

#[test]
fn a_cone_says_how_the_pitch_and_angle_run() {
    let src = "part knob material PLA {\n  body = cone(d1: 34, d2: 26, h: 18)\n  grip = cut knurl(pitch: 1.6, depth: 0.4, angle: 30 deg) on body.side\n}\n";
    let m = clean(src);
    let s = summary(&m, "knob", "grip");
    assert!(s.contains("on the cone the pitch runs") && s.contains("constant lead"), "{s}");
    let full = PI * 18.0 / 3.0 * (17.0 * 17.0 + 17.0 * 13.0 + 13.0 * 13.0);
    let removed = full - volume(&m, "knob");
    assert!(removed > 100.0 && removed < 600.0, "{removed}");
}

#[test]
fn diamond_knurls_of_many_sizes_build_clean() {
    for (d, h, pitch, depth, angle) in [(12.0, 8.0, 1.6, 0.4, 45.0), (20.0, 10.0, 1.6, 0.4, 30.0), (25.0, 6.0, 2.5, 0.6, 60.0), (10.0, 14.0, 2.0, 0.5, 15.0)] {
        let src = format!("part p material PLA {{\n  rod = cylinder(d: {d}, h: {h})\n  grip = cut knurl(pitch: {pitch}, depth: {depth}, angle: {angle} deg) on rod.side\n}}\n");
        let m = clean(&src);
        let removed = PI * d * d / 4.0 * h - volume(&m, "p");
        assert!(removed > 0.0, "{src}: {removed}");
    }
}

#[test]
fn a_diamond_knurl_can_still_only_be_cut_on_a_round_face() {
    let src = "part p material PLA {\n  rod = cylinder(d: 30, h: 20)\n  grip = add knurl(pitch: 2, depth: 0.5, angle: 30 deg) on rod.side\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "E0664" && d.fix.is_some()), "{}", rendered(&m, src));
}
