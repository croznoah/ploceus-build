//! Revolve: exact volumes (Pappus), valid bodies, booleans with revolved solids.

use panda_geom::{Frame, v2, v3};
use panda_kernel::*;
use std::f64::consts::{PI, TAU};

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams::default());
    assert!(m.is_watertight(), "mesh not watertight");
    let (mv, ev) = (m.volume(), mass_props(b).volume);
    assert!((mv - ev).abs() < 0.01 * ev, "mesh volume {mv} vs exact {ev}");
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-7 * b.abs().max(1.0), "{a} != {b}");
}
fn poly(pts: &[(f64, f64)]) -> Profile {
    let n = pts.len();
    let segs = (0..n)
        .map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % n].0, pts[(i + 1) % n].1), role: format!("s{i}") })
        .collect();
    Profile { outer: ProfileLoop { segs }, holes: vec![] }
}

#[test]
fn ring_from_rectangle() {
    let b = revolve(&Frame::WORLD, &poly(&[(5.0, 0.0), (8.0, 0.0), (8.0, 4.0), (5.0, 4.0)]), TAU, &RevolveNames::new("r")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, PI * (64.0 - 25.0) * 4.0);
    assert_eq!(check(&b).genus, Some(1));
}

#[test]
fn shaft_on_axis_is_a_cylinder() {
    let b = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (6.0, 0.0), (6.0, 10.0), (0.0, 10.0)]), TAU, &RevolveNames::new("r")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, PI * 36.0 * 10.0);
}

#[test]
fn stepped_shaft_with_cone() {
    // r 6 for 10 mm, cone down to r 3 over 4 mm, r 3 for 6 mm.
    let b = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (6.0, 0.0), (6.0, 10.0), (3.0, 14.0), (3.0, 20.0), (0.0, 20.0)]), TAU, &RevolveNames::new("r")).unwrap();
    valid(&b);
    let frustum = PI * 4.0 / 3.0 * (36.0 + 18.0 + 9.0);
    close(mass_props(&b).volume, PI * 36.0 * 10.0 + frustum + PI * 9.0 * 6.0);
}

#[test]
fn torus_ring() {
    let c = Profile { outer: circle_loop(v2(10.0, 0.0), 2.0, "tube"), holes: vec![] };
    let b = revolve(&Frame::WORLD, &c, TAU, &RevolveNames::new("o")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, 2.0 * PI * PI * 10.0 * 4.0);
}

#[test]
fn quarter_turn_has_caps() {
    let b = revolve(&Frame::WORLD, &poly(&[(5.0, 0.0), (8.0, 0.0), (8.0, 4.0), (5.0, 4.0)]), PI / 2.0, &RevolveNames::new("r")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, PI * (64.0 - 25.0) * 4.0 / 4.0);
    assert!(b.has_tag(&Tag::new("r", "start")) && b.has_tag(&Tag::new("r", "end")));
}

#[test]
fn quarter_turn_touching_axis() {
    let b = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (8.0, 0.0), (8.0, 4.0), (0.0, 4.0)]), PI / 2.0, &RevolveNames::new("r")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, PI * 64.0 * 4.0 / 4.0);
}

#[test]
fn revolved_cone_cut_by_box_and_hole() {
    // A countersunk washer: hole with a conical mouth, then a box cut and a coaxial bore.
    let washer = revolve(&Frame::WORLD, &poly(&[(3.0, 0.0), (10.0, 0.0), (10.0, 3.0), (5.0, 3.0), (3.0, 1.0)]), TAU, &RevolveNames::new("w")).unwrap();
    valid(&washer);
    let v = mass_props(&washer).volume;
    let expect = PI * (100.0 - 9.0) * 3.0 - PI * 2.0 / 3.0 * (25.0 + 15.0 + 9.0) + PI * 9.0 * 2.0;
    close(v, expect);
    let bore = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -1.0)), &Profile::circle(4.0, "side"), 5.0, &ExtrudeNames::new("bore")).unwrap();
    let cut = boolean(&washer, &bore, BoolOp::Subtract).unwrap();
    valid(&cut);
    let slab = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, 2.0)), &Profile::rect(30.0, 30.0), 5.0, &ExtrudeNames::new("slab")).unwrap();
    let low = boolean(&washer, &slab, BoolOp::Subtract).unwrap();
    valid(&low);
}
