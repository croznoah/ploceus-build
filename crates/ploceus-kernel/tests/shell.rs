//! Offsets and shells: the inside of a part, exact.

use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::*;
use std::f64::consts::PI;

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams::default());
    assert!(m.is_watertight(), "mesh not watertight");
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-7 * b.abs().max(1.0), "{a} != {b}");
}
fn faces(b: &Body, tag: &str) -> Vec<FaceId> {
    (0..b.faces.len() as u32).map(FaceId).filter(|&f| b.faces[f.ix()].tag.to_string() == tag).collect()
}
fn rounded_rect_area(w: f64, d: f64, r: f64) -> f64 {
    w * d - (4.0 - PI) * r * r
}

#[test]
fn open_box() {
    let b = extrude(&Frame::WORLD, &Profile::rect(40.0, 30.0), 20.0, &ExtrudeNames::new("box")).unwrap();
    let s = shell(&b, 2.0, &faces(&b, "box.top"), "in").unwrap();
    valid(&s);
    close(mass_props(&s).volume, 40.0 * 30.0 * 20.0 - 36.0 * 26.0 * 18.0);
}

#[test]
fn closed_box_has_a_void() {
    let b = extrude(&Frame::WORLD, &Profile::rect(40.0, 30.0), 20.0, &ExtrudeNames::new("box")).unwrap();
    let s = shell(&b, 2.0, &[], "in").unwrap();
    valid(&s);
    assert_eq!(s.shells.len(), 2);
    close(mass_props(&s).volume, 40.0 * 30.0 * 20.0 - 36.0 * 26.0 * 16.0);
}

#[test]
fn rounded_box_keeps_round_corners_inside() {
    let b = extrude(&Frame::WORLD, &Profile::rounded_rect(60.0, 40.0, 6.0), 25.0, &ExtrudeNames::new("box")).unwrap();
    let s = shell(&b, 2.0, &faces(&b, "box.top"), "in").unwrap();
    valid(&s);
    close(mass_props(&s).volume, rounded_rect_area(60.0, 40.0, 6.0) * 25.0 - rounded_rect_area(56.0, 36.0, 4.0) * 23.0);
}

#[test]
fn soap_bar_shell() {
    // Every edge rounded r 5, then hollowed 2: the inside is the same shape, r 3, 4 smaller.
    let b = extrude(&Frame::WORLD, &Profile::rect(40.0, 30.0), 20.0, &ExtrudeNames::new("box")).unwrap();
    let all: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).collect();
    let soap = blend(&b, &all, BlendKind::Fillet, 5.0, "r").unwrap();
    let s = shell(&soap, 2.0, &[], "in").unwrap();
    valid(&s);
    let rounded = |x: f64, y: f64, z: f64, r: f64| {
        let (a, b, c) = (x - 2.0 * r, y - 2.0 * r, z - 2.0 * r);
        a * b * c + 2.0 * r * (a * b + a * c + b * c) + PI * r * r * (a + b + c) + 4.0 / 3.0 * PI * r.powi(3)
    };
    close(mass_props(&s).volume, rounded(40.0, 30.0, 20.0, 5.0) - rounded(36.0, 26.0, 16.0, 3.0));
}

#[test]
fn cup_from_a_cylinder() {
    let b = extrude(&Frame::WORLD, &Profile::circle(20.0, "side"), 50.0, &ExtrudeNames::new("cup")).unwrap();
    let s = shell(&b, 1.5, &faces(&b, "cup.top"), "in").unwrap();
    valid(&s);
    close(mass_props(&s).volume, PI * 400.0 * 50.0 - PI * 18.5 * 18.5 * 48.5);
    let _ = (v3(0.0, 0.0, 0.0), Vec3::ZERO);
}

#[test]
fn walls_thicker_than_the_corners_make_sharp_inside_corners() {
    let b = extrude(&Frame::WORLD, &Profile::rounded_rect(60.0, 40.0, 3.0), 25.0, &ExtrudeNames::new("box")).unwrap();
    let s = shell(&b, 4.0, &faces(&b, "box.top"), "in").unwrap();
    valid(&s);
    close(mass_props(&s).volume, rounded_rect_area(60.0, 40.0, 3.0) * 25.0 - 52.0 * 32.0 * 21.0);
    // Exactly as thick as the rounding.
    let b = extrude(&Frame::WORLD, &Profile::rounded_rect(60.0, 40.0, 2.0), 25.0, &ExtrudeNames::new("box")).unwrap();
    let s = shell(&b, 2.0, &faces(&b, "box.top"), "in").unwrap();
    valid(&s);
    close(mass_props(&s).volume, rounded_rect_area(60.0, 40.0, 2.0) * 25.0 - 56.0 * 36.0 * 23.0);
}
