//! Unions of pattern copies along a shared cylinder: opposite radial holes through a tube
//! are coaxial, the same radius, and meet end to end (or overlap) at the axis. The pairs
//! joined first (balanced order) then meet along that shared cylinder.

use ploceus_geom::{Frame, v3};
use ploceus_kernel::{BoolOp, Body, ExtrudeNames, Profile, boolean, check, compound, extrude, mass_props};

/// A hole tool along direction `ang` (radians, round z), radius `r`, from `from` to `to`
/// along that direction from the z axis, at height `z`.
fn radial(ang: f64, r: f64, from: f64, to: f64, z: f64) -> Body {
    let d = v3(ang.cos(), ang.sin(), 0.0);
    extrude(&Frame::from_normal(v3(0.0, 0.0, z) + d * from, d), &Profile::circle(r, "side"), to - from, &ExtrudeNames::new("holes")).unwrap()
}

fn sequential(tools: &[Body]) -> Body {
    let mut seq = tools[0].clone();
    for t in &tools[1..] {
        seq = boolean(&seq, t, BoolOp::Union).unwrap();
    }
    seq
}

fn check_cases(n: usize, from: f64) {
    let tools: Vec<Body> = (0..n).map(|k| radial(std::f64::consts::TAU * k as f64 / n as f64, 1.5, from, 12.0, 5.0)).collect();
    let before = compound::fallbacks();
    let one = compound::combine(tools.clone()).unwrap();
    assert_eq!(compound::fallbacks(), before, "n = {n}, from {from}: the balanced join failed and fell back to one at a time");
    assert!(check(&one).is_valid(), "{:?}", check(&one));
    let seq = sequential(&tools);
    let (v1, v2) = (mass_props(&one).volume, mass_props(&seq).volume);
    assert!((v1 - v2).abs() < 1e-6 * v2, "n = {n}: {v1} vs {v2}");
}

#[test]
fn opposite_radial_holes_meeting_at_the_axis_join_in_pairs() {
    for n in [4, 6, 8] {
        check_cases(n, 0.0);
    }
}

#[test]
fn opposite_radial_holes_through_the_axis_join_in_pairs() {
    for n in [4, 6, 8] {
        check_cases(n, -12.0);
    }
}

#[test]
fn radial_holes_cut_from_a_tube_in_one_boolean() {
    let tube = extrude(&Frame::WORLD, &Profile { outer: ploceus_kernel::circle_loop(ploceus_geom::v2(0.0, 0.0), 10.0, "outer"), holes: vec![ploceus_kernel::circle_loop(ploceus_geom::v2(0.0, 0.0), 8.0, "inner")] }, 10.0, &ExtrudeNames::new("tube")).unwrap();
    let tools: Vec<Body> = (0..6).map(|k| radial(std::f64::consts::TAU * k as f64 / 6.0, 1.5, 0.0, 12.0, 5.0)).collect();
    let before = compound::fallbacks();
    let tool = compound::combine(tools.clone()).unwrap();
    assert_eq!(compound::fallbacks(), before);
    let cut = boolean(&tube, &tool, BoolOp::Subtract).unwrap();
    assert!(check(&cut).is_valid());
    let seq = sequential(&tools);
    let cut2 = boolean(&tube, &seq, BoolOp::Subtract).unwrap();
    assert!((mass_props(&cut).volume - mass_props(&cut2).volume).abs() < 1e-6 * mass_props(&cut2).volume);
}

#[test]
fn equal_cylinders_crossing_meet_in_two_ellipses() {
    // The Steinmetz solid: two cylinders of radius r whose axes cross at angle th share
    // 16 r^3 / (3 sin th).
    let r = 1.5;
    for deg in [90.0f64, 60.0, 45.0] {
        let th = deg.to_radians();
        let a = radial(0.0, r, -12.0, 12.0, 5.0);
        let b = radial(th, r, -12.0, 12.0, 5.0);
        let both = boolean(&a, &b, BoolOp::Intersect).unwrap();
        assert!(check(&both).is_valid(), "{deg}: {:?}", check(&both));
        let want = 16.0 * r * r * r / (3.0 * th.sin());
        let got = mass_props(&both).volume;
        assert!((got - want).abs() < 1e-6 * want, "{deg} degrees: {got} vs {want}");
        let u = boolean(&a, &b, BoolOp::Union).unwrap();
        assert!(check(&u).is_valid());
        let va = mass_props(&a).volume;
        assert!((mass_props(&u).volume - (2.0 * va - want)).abs() < 1e-6 * va);
    }
}

#[test]
fn crosses_of_equal_holes_join_each_other() {
    // Two crosses of through holes at 60 degrees sharing a cylinder: their touching points
    // coincide and every curve on the shared cylinder passes through them.
    let pi = std::f64::consts::PI;
    let t = |k: f64| radial(k * pi / 3.0, 1.5, -12.0, 12.0, 5.0);
    let u01 = boolean(&t(0.0), &t(1.0), BoolOp::Union).unwrap();
    let u23 = boolean(&t(2.0), &t(3.0), BoolOp::Union).unwrap();
    let all = boolean(&u01, &u23, BoolOp::Union).unwrap();
    assert!(check(&all).is_valid(), "{:?}", check(&all));
    let seq = sequential(&[t(0.0), t(1.0), t(2.0)]);
    assert!((mass_props(&all).volume - mass_props(&seq).volume).abs() < 1e-6 * mass_props(&seq).volume);
}
