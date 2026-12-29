//! Booleans whose faces meet in section curves (no closed form): crossing cylinders,
//! slanted planes through cylinders, cylinders through spheres and cones.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::PI;

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams::default());
    assert!(m.is_watertight(), "mesh not watertight");
    let (mv, ev) = (m.volume(), mass_props(b).volume);
    assert!((mv - ev).abs() < 0.01 * ev, "mesh volume {mv} vs exact {ev}");
}
fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b}");
}
fn cyl(name: &str, frame: Frame, r: f64, h: f64) -> Body {
    extrude(&frame, &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}
fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}

/// Volume removed by a cylinder of radius r drilled right through a cylinder of radius R
/// (r < R), axes crossing at right angles: 8 int_0^r sqrt(r^2 - x^2) sqrt(R^2 - x^2) dx.
fn cross_bore(r: f64, big: f64) -> f64 {
    let n = 200_000;
    let mut s = 0.0;
    for i in 0..n {
        let x = (i as f64 + 0.5) / n as f64 * r;
        s += (r * r - x * x).sqrt() * (big * big - x * x).sqrt();
    }
    8.0 * s * r / n as f64
}

#[test]
fn cross_drilled_hole_through_a_shaft() {
    let shaft = cyl("shaft", Frame::WORLD, 10.0, 40.0);
    let side = Frame::from_normal(v3(-15.0, 0.0, 20.0), Vec3::X);
    let drill = cyl("drill", side, 3.0, 30.0);
    let r = boolean(&shaft, &drill, BoolOp::Subtract).unwrap();
    valid(&r);
    close(mass_props(&r).volume, PI * 100.0 * 40.0 - cross_bore(3.0, 10.0), 1e-6);
}

#[test]
fn cross_drilled_holes_in_a_block() {
    let b = block("b", Vec3::ZERO, 20.0, 20.0, 40.0);
    let down = cyl("down", Frame::WORLD.offset(v3(0.0, 0.0, 10.0)), 3.0, 31.0);
    let b = boolean(&b, &down, BoolOp::Subtract).unwrap();
    let across = cyl("across", Frame::from_normal(v3(-11.0, 0.0, 20.0), Vec3::X), 2.0, 22.0);
    let r = boolean(&b, &across, BoolOp::Subtract).unwrap();
    valid(&r);
    // The block loses both bores, minus their overlap (the small one through the big one).
    let expect = 8000.0 * 2.0 - PI * 9.0 * 30.0 - PI * 4.0 * 20.0 + cross_bore(2.0, 3.0);
    close(mass_props(&r).volume, expect, 1e-6);
}

#[test]
fn equal_cylinders_cross_steinmetz() {
    let a = cyl("a", Frame::from_normal(v3(-10.0, 0.0, 0.0), Vec3::X), 4.0, 20.0);
    let b = cyl("b", Frame::from_normal(v3(0.0, -10.0, 0.0), Vec3::Y), 4.0, 20.0);
    let i = boolean(&a, &b, BoolOp::Intersect).unwrap();
    valid(&i);
    close(mass_props(&i).volume, 16.0 / 3.0 * 64.0, 1e-6);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    valid(&u);
    close(mass_props(&u).volume, 2.0 * PI * 16.0 * 20.0 - 16.0 / 3.0 * 64.0, 1e-6);
}

#[test]
fn slanted_cut_through_a_cylinder() {
    let c = cyl("c", Frame::WORLD, 5.0, 20.0);
    // A slab whose top is tilted 30 degrees: everything above the plane goes.
    let n = v3(0.0, -(30f64.to_radians()).sin(), (30f64.to_radians()).cos());
    let tool = extrude(&Frame::from_normal(v3(0.0, 0.0, 10.0), n), &Profile::rect(40.0, 40.0), 30.0, &ExtrudeNames::new("t")).unwrap();
    let r = boolean(&c, &tool, BoolOp::Subtract).unwrap();
    valid(&r);
    // A plane through the axis at mid-height halves the volume symmetrically about z = 10.
    close(mass_props(&r).volume, PI * 25.0 * 10.0, 1e-6);
}

#[test]
fn hole_through_a_ball() {
    use ploceus_geom::v2;
    let r = 8.0f64;
    let segs = vec![
        Seg::Arc { c: v2(0.0, 0.0), r, a0: -PI / 2.0, sweep: PI, role: "ball".into() },
        Seg::Line { a: v2(0.0, r), b: v2(0.0, -r), role: "axis".into() },
    ];
    let ball = revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, 2.0 * PI, &RevolveNames::new("b")).unwrap();
    valid(&ball);
    close(mass_props(&ball).volume, 4.0 / 3.0 * PI * r.powi(3), 1e-6);
    // A 4 mm hole straight down through the centre leaves a ring 2 h (2 sqrt(r^2 - a^2)) tall:
    // V = 4/3 pi (r^2 - a^2)^(3/2).
    let a = 2.0f64;
    let hole = cyl("h", Frame::WORLD.offset(v3(0.0, 0.0, -10.0)), a, 20.0);
    let ring = boolean(&ball, &hole, BoolOp::Subtract).unwrap();
    valid(&ring);
    close(mass_props(&ring).volume, 4.0 / 3.0 * PI * (r * r - a * a).powf(1.5), 1e-6);
    // Across, off centre: a hole along x at z = 3.
    let side = cyl("s", Frame::new(v3(-10.0, 0.0, 3.0), v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0)), 1.5, 20.0);
    let drilled = boolean(&ball, &side, BoolOp::Subtract).unwrap();
    valid(&drilled);
    // A box through the ball's middle: the slab -2 < z < 2 of the ball.
    let slab = block("k", v3(0.0, 0.0, -2.0), 30.0, 30.0, 4.0);
    let mid = boolean(&ball, &slab, BoolOp::Intersect).unwrap();
    valid(&mid);
    close(mass_props(&mid).volume, PI * (r * r * 4.0 - 2.0 * 8.0 / 3.0), 1e-6);
}

/// A quarter-turn dome: the arc from the axis down to the equator, swept 90 degrees. Its
/// face is a sphere octant.
#[test]
fn dome_sector() {
    use ploceus_geom::v2;
    let r = 10.0f64;
    let segs = vec![
        Seg::Line { a: v2(0.0, -r), b: v2(r, -r), role: "floor".into() },
        Seg::Arc { c: v2(0.0, -r), r, a0: 0.0, sweep: PI / 2.0, role: "dome".into() },
        Seg::Line { a: v2(0.0, 0.0), b: v2(0.0, -r), role: "axis".into() },
    ];
    let b = revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, PI / 2.0, &RevolveNames::new("d")).unwrap();
    valid(&b);
    close(mass_props(&b).volume, 4.0 / 3.0 * PI * r.powi(3) / 8.0, 1e-6);
    // The fillet-corner tool: a square column with a sphere octant taken out of it.
    let segs = vec![
        Seg::Line { a: v2(r, 0.0), b: v2(0.0, 0.0), role: "tool1".into() },
        Seg::Arc { c: v2(0.0, -r), r, a0: PI / 2.0, sweep: -PI / 2.0, role: "face".into() },
        Seg::Line { a: v2(r, -r), b: v2(r, 0.0), role: "tool2".into() },
    ];
    let t = revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, PI / 2.0, &RevolveNames::new("t")).unwrap();
    valid(&t);
    close(mass_props(&t).volume, PI * r.powi(3) / 4.0 - 4.0 / 3.0 * PI * r.powi(3) / 8.0, 1e-6);
}

/// A mug's half-ring handle, its section a square with rounded corners, let into the wall:
/// at the flat side's rim the wall just grazes the round, where two crossings are one.
#[test]
fn a_ring_handle_let_into_a_mug() {
    let mug = cyl("mug", Frame::WORLD, 44.0, 80.0);
    let line = |a: (f64, f64), b: (f64, f64), n: &str| Seg::Line { a: v2(a.0, a.1), b: v2(b.0, b.1), role: n.into() };
    let arc = |c: (f64, f64), a0: f64, n: &str| Seg::Arc { c: v2(c.0, c.1), r: 6.0, a0, sweep: PI / 2.0, role: n.into() };
    let segs = vec![
        line((19.0, -6.0), (21.0, -6.0), "low"),
        arc((21.0, 0.0), -PI / 2.0, "r1"),
        arc((21.0, 0.0), 0.0, "r2"),
        line((21.0, 6.0), (19.0, 6.0), "high"),
        arc((19.0, 0.0), PI / 2.0, "r3"),
        arc((19.0, 0.0), PI, "r4"),
    ];
    let p = Profile { outer: ProfileLoop { segs }, holes: vec![] };
    let f = Frame { origin: v3(42.5, 0.0, 42.0), x: v3(0.0, 0.0, -1.0), y: v3(1.0, 0.0, 0.0), z: v3(0.0, -1.0, 0.0) };
    let ring = revolve(&f, &p, PI, &RevolveNames::new("handle")).unwrap();
    let (a, b) = (mass_props(&mug).volume, mass_props(&ring).volume);
    let r = boolean(&mug, &ring, BoolOp::Union).unwrap();
    let both = boolean(&mug, &ring, BoolOp::Intersect).unwrap();
    valid(&r);
    close(mass_props(&r).volume, a + b - mass_props(&both).volume, 1e-9);
}
