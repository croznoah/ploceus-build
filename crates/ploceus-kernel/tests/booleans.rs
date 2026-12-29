//! Booleans: exact volumes, valid topology, clean faces after merging.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::PI;

fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(
        &Frame::WORLD.offset(at),
        &Profile::rect(w, d),
        h,
        &ExtrudeNames::new(name),
    )
    .unwrap()
}
fn cyl(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(
        &Frame::WORLD.offset(at),
        &Profile::circle(r, "side"),
        h,
        &ExtrudeNames::new(name),
    )
    .unwrap()
}
fn valid(b: &Body) -> CheckReport {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams::default());
    assert!(m.is_watertight(), "mesh not watertight");
    r
}
fn vol(b: &Body) -> f64 {
    mass_props(b).volume
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
}

#[test]
fn union_overlapping_boxes() {
    let a = block("a", Vec3::ZERO, 20.0, 20.0, 10.0);
    let b = block("b", v3(5.0, 5.0, 5.0), 20.0, 20.0, 10.0);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    let r = valid(&u);
    assert_eq!(r.genus, Some(0));
    close(vol(&u), 4000.0 + 4000.0 - 15.0 * 15.0 * 5.0);
    let i = boolean(&a, &b, BoolOp::Intersect).unwrap();
    valid(&i);
    close(vol(&i), 15.0 * 15.0 * 5.0);
    assert_eq!(i.counts(), (8, 12, 6, 6, 1));
    let s = boolean(&a, &b, BoolOp::Subtract).unwrap();
    valid(&s);
    close(vol(&s), 4000.0 - 15.0 * 15.0 * 5.0);
}

#[test]
fn stacked_boxes_merge_into_one() {
    let a = block("a", Vec3::ZERO, 20.0, 10.0, 5.0);
    let b = block("b", v3(0.0, 0.0, 5.0), 20.0, 10.0, 7.0);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    valid(&u);
    close(vol(&u), 20.0 * 10.0 * 12.0);
    assert_eq!(
        u.counts(),
        (8, 12, 6, 6, 1),
        "coplanar sides and collinear edges should merge"
    );
}

#[test]
fn boss_on_top_face() {
    let a = block("base", Vec3::ZERO, 40.0, 30.0, 5.0);
    let b = block("boss", v3(3.0, 2.0, 5.0), 10.0, 8.0, 4.0);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    let r = valid(&u);
    assert_eq!(r.genus, Some(0));
    close(vol(&u), 6000.0 + 320.0);
    assert_eq!(u.counts(), (16, 24, 11, 12, 1));
    // The base's top keeps its name and gains a hole loop where the boss stands.
    let top: Vec<_> = u.faces_tagged("base", Some("top")).collect();
    assert_eq!(top.len(), 1);
    assert_eq!(u.faces[top[0].ix()].loops.len(), 2);
}

#[test]
fn pocket_from_top() {
    let a = block("body", Vec3::ZERO, 40.0, 30.0, 20.0);
    let tool = block("cavity", v3(0.0, 0.0, 4.0), 36.0, 26.0, 20.0);
    let s = boolean(&a, &tool, BoolOp::Subtract).unwrap();
    let r = valid(&s);
    assert_eq!(r.genus, Some(0));
    close(vol(&s), 40.0 * 30.0 * 20.0 - 36.0 * 26.0 * 16.0);
    // The floor is the tool's bottom face, reversed.
    let floor: Vec<_> = s.faces_tagged("cavity", Some("bottom")).collect();
    assert_eq!(floor.len(), 1);
    let n = s.face_normal(floor[0], 0.0, 0.0);
    assert!(
        n.distance(v3(0.0, 0.0, 1.0)) < 1e-12,
        "floor faces up: {n:?}"
    );
}

#[test]
fn through_hole_and_blind_hole() {
    let a = block("plate", Vec3::ZERO, 30.0, 20.0, 6.0);
    let h = cyl("hole", v3(4.0, 1.0, -1.0), 2.5, 8.0);
    let s = boolean(&a, &h, BoolOp::Subtract).unwrap();
    let r = valid(&s);
    assert_eq!(r.genus, Some(1));
    close(vol(&s), 3600.0 - PI * 2.5 * 2.5 * 6.0);
    let blind = cyl("pilot", v3(-6.0, 0.0, 2.0), 1.25, 10.0);
    let s2 = boolean(&s, &blind, BoolOp::Subtract).unwrap();
    let r = valid(&s2);
    assert_eq!(r.genus, Some(1));
    close(
        vol(&s2),
        3600.0 - PI * 2.5 * 2.5 * 6.0 - PI * 1.25 * 1.25 * 4.0,
    );
}

#[test]
fn posts_on_floor() {
    let a = block("base", Vec3::ZERO, 40.0, 30.0, 3.0);
    let mut acc = a;
    for (i, (x, y)) in [(-12.0, -8.0), (12.0, -8.0), (12.0, 8.0), (-12.0, 8.0)]
        .into_iter()
        .enumerate()
    {
        let p = cyl(&format!("post{i}"), v3(x, y, 3.0), 3.5, 5.0);
        acc = boolean(&acc, &p, BoolOp::Union).unwrap();
        valid(&acc);
    }
    close(vol(&acc), 3600.0 + 4.0 * PI * 3.5 * 3.5 * 5.0);
}

#[test]
fn cylinder_cutting_an_edge() {
    // A cylinder whose axis is parallel to a side face, cutting into it (plane/cylinder lines).
    let a = block("body", Vec3::ZERO, 20.0, 20.0, 10.0);
    let c = cyl("notch", v3(10.0, 0.0, -1.0), 4.0, 12.0);
    let s = boolean(&a, &c, BoolOp::Subtract).unwrap();
    valid(&s);
    close(vol(&s), 4000.0 - PI * 16.0 / 2.0 * 10.0);
    let u = boolean(&a, &c, BoolOp::Union).unwrap();
    valid(&u);
    close(vol(&u), 4000.0 + PI * 16.0 / 2.0 * 10.0 + PI * 16.0 * 2.0);
}

#[test]
fn crossing_cylinders_with_parallel_axes() {
    let a = cyl("a", Vec3::ZERO, 5.0, 10.0);
    let b = cyl("b", v3(6.0, 0.0, 2.0), 5.0, 10.0);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    valid(&u);
    // Lens area of two r=5 circles at distance 6.
    let (r, d): (f64, f64) = (5.0, 6.0);
    let lens = 2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt();
    close(vol(&u), 2.0 * PI * 25.0 * 10.0 - lens * 8.0);
}

#[test]
fn disjoint_union_has_two_shells_and_inner_void() {
    let a = block("a", Vec3::ZERO, 10.0, 10.0, 10.0);
    let b = block("b", v3(20.0, 0.0, 0.0), 10.0, 10.0, 10.0);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    valid(&u);
    assert_eq!(u.shells.len(), 2);
    let big = block("big", Vec3::ZERO, 30.0, 30.0, 30.0);
    let void = block("void", v3(0.0, 0.0, 10.0), 10.0, 10.0, 10.0);
    let s = boolean(&big, &void, BoolOp::Subtract).unwrap();
    valid(&s);
    assert_eq!(s.shells.len(), 2);
    close(vol(&s), 27000.0 - 1000.0);
}

#[test]
fn cut_removing_everything_is_reported() {
    let a = block("a", Vec3::ZERO, 10.0, 10.0, 10.0);
    let b = block("b", v3(0.0, 0.0, -1.0), 20.0, 20.0, 20.0);
    let e = boolean(&a, &b, BoolOp::Subtract).unwrap_err();
    assert!(e.message.contains("empty"), "{e}");
}

#[test]
fn merged_face_names_survive_later_booleans() {
    // A leg flush with the base's +y side: their side faces merge into one.
    let base = block("base", Vec3::ZERO, 40.0, 20.0, 3.0);
    let leg = block("leg", v3(0.0, 8.5, 3.0), 40.0, 3.0, 22.0);
    let u = boolean(&base, &leg, BoolOp::Union).unwrap();
    let side = Tag {
        feature: "leg".into(),
        role: "side(+y)".into(),
        instance: 0,
    };
    assert!(u.has_tag(&side), "merged name lost by the union itself");
    // A later cut elsewhere must not drop the merged name.
    let hole = cyl("hole", v3(-12.0, -3.0, -1.0), 2.25, 5.0);
    let c = boolean(&u, &hole, BoolOp::Subtract).unwrap();
    valid(&c);
    assert!(c.has_tag(&side), "merged name lost by a later boolean");
}

/// A disc standing on a larger one, its edge closer to the larger one's than a polygon drawn
/// for a circle stands off it: still one face with the other's outline inside it.
#[test]
fn an_outline_just_inside_a_circle_is_inside_it() {
    let disc = |r: f64, a0: f64, z: f64, name: &str| {
        let half = |a0: f64| Seg::Arc { c: v2(0.0, 0.0), r, a0, sweep: PI, role: "side".into() };
        extrude(&Frame::WORLD.offset(v3(0.0, 0.0, z)), &Profile { outer: ProfileLoop { segs: vec![half(a0), half(a0 + PI)] }, holes: vec![] }, 3.0, &ExtrudeNames::new(name)).unwrap()
    };
    let big = disc(36.65, 0.0, 0.0, "big");
    for gap in [0.15, 0.01, 1e-3] {
        for a0 in [0.05, 0.4, 1.0] {
            let small = disc(36.65 - gap, a0, 3.0, "small");
            let e = boolean(&big, &small, BoolOp::Intersect).unwrap_err();
            assert!(e.is(FaultKind::Empty), "{gap} {a0}: {e}");
            let (u, c) = (boolean(&big, &small, BoolOp::Union).unwrap(), boolean(&big, &small, BoolOp::Subtract).unwrap());
            assert!((vol(&u) - vol(&big) - vol(&small)).abs() < 1e-6 * vol(&big) && (vol(&c) - vol(&big)).abs() < 1e-6 * vol(&big), "{gap} {a0}");
        }
    }
}
