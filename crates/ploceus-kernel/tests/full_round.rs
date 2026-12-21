//! Full rounds: a whole flat face replaced by the round touching it and both its sides.
//! Closed forms: a box's top full-rounded is a half cylinder of radius t/2 (volume falls by
//! (t r - pi r^2 / 2) L); a slot's end full-rounded gains the same section on its depth.

use ploceus_geom::{Frame, Surface, Vec3, v2, v3};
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
fn vol(b: &Body) -> f64 {
    mass_props(b).volume
}
fn close(a: f64, b: f64, rel: f64) {
    eprintln!("closed form {b}: off by {:.2e}", a - b);
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b} (off by {:e})", a - b);
}
fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}
/// The one face lying on the plane through `p` with outward normal `n`.
fn face_on(b: &Body, p: Vec3, n: Vec3) -> FaceId {
    let fs: Vec<FaceId> = (0..b.faces.len() as u32)
        .map(FaceId)
        .filter(|&f| match b.surface_of(f) {
            Surface::Plane { frame } => {
                let fn_ = frame.z * if b.faces[f.ix()].sense { 1.0 } else { -1.0 };
                fn_.dot(n) > 1.0 - 1e-9 && (p - frame.origin).dot(frame.z).abs() < 1e-9
            }
            _ => false,
        })
        .collect();
    assert_eq!(fs.len(), 1, "faces on the plane through {p:?}: {fs:?}");
    fs[0]
}
fn round_faces(b: &Body, feature: &str) -> Vec<FaceId> {
    (0..b.faces.len() as u32).map(FaceId).filter(|&f| b.faces[f.ix()].tag.to_string() == format!("{feature}.face")).collect()
}

#[test]
fn full_round_of_a_box_top_is_a_half_cylinder() {
    for (w, d) in [(60.0, 10.0), (10.0, 60.0)] {
        let body = block("body", Vec3::ZERO, w, d, 20.0);
        let top = face_on(&body, v3(0.0, 0.0, 20.0), Vec3::Z);
        let (out, info) = full_round(&body, &[top], "round").unwrap();
        valid(&out);
        let (t, len) = (w.min(d), w.max(d));
        let r = t / 2.0;
        close(info[0].radius, r, 1e-12);
        assert!(info[0].outside);
        close(vol(&out), w * d * 20.0 - (t * r - PI * r * r / 2.0) * len, 1e-9);
        let faces = round_faces(&out, "round");
        assert_eq!(faces.len(), 1);
        match out.surface_of(faces[0]) {
            Surface::Cylinder { frame, radius } => {
                close(*radius, r, 1e-12);
                // Axis along the long way, at the top less the radius.
                assert!(frame.z.cross(if w > d { Vec3::X } else { Vec3::Y }).length() < 1e-12);
                close(frame.origin.z, 20.0 - r, 1e-12);
            }
            s => panic!("the round lies on a {}", s.kind()),
        }
        close(face_area_centroid(&out, faces[0]).0, PI * r * len, 1e-6);
        // Nothing of the top is left.
        assert!(!(0..out.faces.len()).any(|f| out.faces[f].tag.to_string() == "body.top"));
    }
}

#[test]
fn full_round_of_a_drafted_rib_touches_all_three_faces() {
    // A rib 6 wide at the foot narrowing to 4 at the top, 10 tall, 40 long (along y).
    let pts = [(-3.0, 0.0), (3.0, 0.0), (2.0, 10.0), (-2.0, 10.0)];
    let roles = ["bottom", "side(+x)", "top", "side(-x)"];
    let segs = (0..4).map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % 4].0, pts[(i + 1) % 4].1), role: roles[i].into() }).collect();
    // Section in x-z, run along -y.. +y.
    let frame = Frame { origin: v3(0.0, 20.0, 0.0), x: Vec3::X, y: Vec3::Z, z: -Vec3::Y };
    let rib = extrude(&frame, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, 40.0, &ExtrudeNames::new("rib")).unwrap();
    let top = face_on(&rib, v3(0.0, 0.0, 10.0), Vec3::Z);
    let (out, info) = full_round(&rib, &[top], "round").unwrap();
    valid(&out);
    let r = info[0].radius;
    let faces = round_faces(&out, "round");
    let Surface::Cylinder { frame: cf, radius } = out.surface_of(faces[0]).clone() else { panic!() };
    close(radius, r, 1e-12);
    // The axis is r from the top plane and from both drafted side planes.
    let c = cf.origin;
    close(10.0 - c.z, r, 1e-9);
    for sx in [1.0, -1.0] {
        // Side through (3 sx, 0) and (2 sx, 10): outward normal (10, 1)/|.| times sx in x.
        let n = v3(10.0 * sx, 0.0, 1.0).normalized();
        let p = v3(3.0 * sx, 0.0, 0.0);
        close((p - c).dot(n), r, 1e-9);
    }
    // Wider than the top's half width (the sides open downward) but under the foot's.
    assert!(r > 2.0 && r < 3.0, "radius {r}");
}

#[test]
fn full_round_of_a_slot_end_fills_its_inside_corners() {
    // A slot 8 wide, 5 deep, from x = -15 to 15 in a plate 10 thick.
    let plate = block("plate", Vec3::ZERO, 60.0, 40.0, 10.0);
    let slot = block("slot", v3(0.0, 0.0, 5.0), 30.0, 8.0, 6.0);
    let body = boolean(&plate, &slot, BoolOp::Subtract).unwrap();
    let end = face_on(&body, v3(15.0, 0.0, 0.0), -Vec3::X);
    let (out, info) = full_round(&body, &[end], "round").unwrap();
    valid(&out);
    assert!(!info[0].outside);
    close(info[0].radius, 4.0, 1e-12);
    close(vol(&out), vol(&body) + (8.0 * 4.0 - PI * 16.0 / 2.0) * 5.0, 1e-9);
    let faces = round_faces(&out, "round");
    assert_eq!(faces.len(), 1);
    let Surface::Cylinder { frame, .. } = out.surface_of(faces[0]).clone() else { panic!() };
    assert!(frame.z.cross(Vec3::Z).length() < 1e-12);
    close(frame.origin.x, 11.0, 1e-12);
    close(frame.origin.y, 0.0, 1e-12);
}

#[test]
fn full_round_refuses_a_face_wider_than_its_sides_are_deep() {
    let body = block("body", Vec3::ZERO, 60.0, 40.0, 10.0);
    let top = face_on(&body, v3(0.0, 0.0, 10.0), Vec3::Z);
    let e = full_round(&body, &[top], "round").unwrap_err();
    assert!(e.message.contains("would run past the end of"), "{}", e.message);
    // And a face that is not four-sided.
    let disk = extrude(&Frame::WORLD, &Profile::circle(5.0, "side"), 10.0, &ExtrudeNames::new("disk")).unwrap();
    let top = face_on(&disk, v3(0.0, 0.0, 10.0), Vec3::Z);
    assert!(full_round(&disk, &[top], "round").is_err());
}
