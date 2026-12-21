//! Revolve: exact volumes (Pappus), valid bodies, booleans with revolved solids.

use ploceus_geom::{Frame, v2, v3};
use ploceus_kernel::*;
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

// ---- Pointed tips: a slanted line that reaches the axis is a cone with its apex on the face.

fn cone_volume(r: f64, h: f64) -> f64 {
    PI * r * r * h / 3.0
}

#[test]
fn pointed_cone_full_turn() {
    // cone(d1: 12, d2: 0, h: 15)
    let b = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (6.0, 0.0), (0.0, 15.0)]), TAU, &RevolveNames::new("c")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, cone_volume(6.0, 15.0));
    assert_eq!(check(&b).genus, Some(0));
}

#[test]
fn pointed_cone_downward_and_both_ends() {
    // Apex at the bottom (a countersink's shape), and a double cone (a diamond) with two apexes.
    let down = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (5.0, 8.0), (0.0, 8.0)]), TAU, &RevolveNames::new("d")).unwrap();
    valid(&down);
    close(mass_props(&down).volume, cone_volume(5.0, 8.0));
    let diamond = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (4.0, 3.0), (0.0, 10.0)]), TAU, &RevolveNames::new("g")).unwrap();
    valid(&diamond);
    close(mass_props(&diamond).volume, cone_volume(4.0, 3.0) + cone_volume(4.0, 7.0));
}

#[test]
fn pointed_tip_on_a_shaft_and_partial_turns() {
    // A pencil: shaft r 4 for 20 mm, then a point 10 mm long.
    let pts = [(0.0, 0.0), (4.0, 0.0), (4.0, 20.0), (0.0, 30.0)];
    let b = revolve(&Frame::WORLD, &poly(&pts), TAU, &RevolveNames::new("p")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, PI * 16.0 * 20.0 + cone_volume(4.0, 10.0));
    for deg in [30.0f64, 90.0, 170.0, 200.0, 300.0] {
        let a = deg.to_radians();
        let q = revolve(&Frame::WORLD, &poly(&pts), a, &RevolveNames::new("p")).unwrap();
        valid(&q);
        close(mass_props(&q).volume, (PI * 16.0 * 20.0 + cone_volume(4.0, 10.0)) * a / TAU);
    }
}

#[test]
fn pointed_cone_through_booleans() {
    let c = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (6.0, 0.0), (0.0, 15.0)]), TAU, &RevolveNames::new("c")).unwrap();
    // Cut the tip off with a slab: a frustum r 6 -> r 2 over 10 mm.
    let slab = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, 10.0)), &Profile::rect(30.0, 30.0), 10.0, &ExtrudeNames::new("slab")).unwrap();
    let low = boolean(&c, &slab, BoolOp::Subtract).unwrap();
    valid(&low);
    close(mass_props(&low).volume, PI * 10.0 / 3.0 * (36.0 + 12.0 + 4.0));
    // Keep only the tip.
    let tip = boolean(&c, &slab, BoolOp::Intersect).unwrap();
    valid(&tip);
    close(mass_props(&tip).volume, cone_volume(2.0, 5.0));
    // A cross hole below the tip.
    let hole = extrude(&Frame { origin: v3(-10.0, 0.0, 4.0), x: v3(0.0, 1.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(1.0, 0.0, 0.0) }, &Profile::circle(1.0, "side"), 20.0, &ExtrudeNames::new("h")).unwrap();
    let drilled = boolean(&c, &hole, BoolOp::Subtract).unwrap();
    valid(&drilled);
    assert!(mass_props(&drilled).volume < cone_volume(6.0, 15.0));
    // Stand it on a plate.
    let plate = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -3.0)), &Profile::rect(20.0, 20.0), 3.0, &ExtrudeNames::new("plate")).unwrap();
    let on = boolean(&plate, &c, BoolOp::Union).unwrap();
    valid(&on);
    close(mass_props(&on).volume, 1200.0 + cone_volume(6.0, 15.0));
}

#[test]
fn outline_pinched_on_the_axis_is_refused() {
    let e = revolve(&Frame::WORLD, &poly(&[(0.0, 5.0), (5.0, 0.0), (5.0, 10.0)]), TAU, &RevolveNames::new("x")).unwrap_err();
    assert!(e.to_string().contains("pinch"), "{e}");
}

#[test]
fn pointed_cone_cut_through_its_apex() {
    let c = revolve(&Frame::WORLD, &poly(&[(0.0, 0.0), (6.0, 0.0), (0.0, 15.0)]), TAU, &RevolveNames::new("c")).unwrap();
    // A plane through the axis halves it (the section runs through the apex).
    let half_box = extrude(&Frame::WORLD.offset(v3(10.0, 0.0, -1.0)), &Profile::rect(20.0, 40.0), 20.0, &ExtrudeNames::new("hb")).unwrap();
    let half = boolean(&c, &half_box, BoolOp::Subtract).unwrap();
    valid(&half);
    close(mass_props(&half).volume, cone_volume(6.0, 15.0) / 2.0);
    // A quarter: two planes through the axis.
    let q_box = extrude(&Frame::WORLD.offset(v3(10.0, 10.0, -1.0)), &Profile::rect(20.0, 20.0), 20.0, &ExtrudeNames::new("qb")).unwrap();
    let quarter = boolean(&c, &q_box, BoolOp::Intersect).unwrap();
    valid(&quarter);
    close(mass_props(&quarter).volume, cone_volume(6.0, 15.0) / 4.0);
    // A bore along the axis takes the apex away: a cone minus a cylinder r 1.
    let bore = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -1.0)), &Profile::circle(1.0, "side"), 20.0, &ExtrudeNames::new("bore")).unwrap();
    let bored = boolean(&c, &bore, BoolOp::Subtract).unwrap();
    valid(&bored);
    // Cylinder part inside the cone: r 1 up to h where the cone's radius is 1 (h = 12.5),
    // plus the small cone above it.
    let inside = PI * 1.0 * 12.5 + cone_volume(1.0, 2.5);
    close(mass_props(&bored).volume, cone_volume(6.0, 15.0) - inside);
    // A tip buried in a block: the apex is inside the other body.
    let block = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, 12.0)), &Profile::rect(10.0, 10.0), 6.0, &ExtrudeNames::new("blk")).unwrap();
    let joined = boolean(&c, &block, BoolOp::Union).unwrap();
    valid(&joined);
    close(mass_props(&joined).volume, PI * 12.0 / 3.0 * (36.0 + 7.2 + 1.44) + 600.0);
}

#[test]
fn pointed_tips_at_any_height_and_frame() {
    // Apex below the frame origin (a pointed pit's cutter), and on a tilted, moved frame.
    let pts = [(0.0, -6.0), (5.0, 0.0), (5.0, 0.5), (0.0, 0.5)];
    let expect = cone_volume(5.0, 6.0) + PI * 25.0 * 0.5;
    let b = revolve(&Frame::WORLD, &poly(&pts), TAU, &RevolveNames::new("p")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, expect);
    let z = v3(0.3, -0.5, 0.8).normalized();
    let x = v3(0.0, 0.8, 0.5).cross(z).normalized();
    let f = Frame { origin: v3(3.0, -2.0, 7.0), x, y: z.cross(x), z };
    let t = revolve(&f, &poly(&pts), TAU, &RevolveNames::new("p")).unwrap();
    valid(&t);
    close(mass_props(&t).volume, expect);
    // Cut as a pit into a block.
    let block = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, -10.0)), &Profile::rect(20.0, 20.0), 10.0, &ExtrudeNames::new("blk")).unwrap();
    let pit = boolean(&block, &b, BoolOp::Subtract).unwrap();
    valid(&pit);
    close(mass_props(&pit).volume, 4000.0 - cone_volume(5.0, 6.0));
}
