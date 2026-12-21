//! Primitive solids: valid B-rep, exact mass properties, watertight meshes.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::profile::circle_loop;
use ploceus_kernel::*;
use std::f64::consts::PI;

fn assert_valid(b: &Body) -> CheckReport {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    r
}

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

fn tilted() -> Frame {
    Frame::new(v3(3.0, -7.0, 2.5), v3(0.3, -0.2, 1.0), v3(1.0, 0.4, 0.0))
}

#[test]
fn box_is_exact_and_valid() {
    for frame in [Frame::WORLD, tilted()] {
        let b = extrude(
            &frame,
            &Profile::rect(20.0, 10.0),
            5.0,
            &ExtrudeNames::new("body"),
        )
        .unwrap();
        let r = assert_valid(&b);
        assert_eq!(r.genus, Some(0));
        assert_eq!(b.counts(), (8, 12, 6, 6, 1));
        let m = mass_props(&b);
        assert!(rel(m.volume, 1000.0) < 1e-12, "volume {}", m.volume);
        assert!(
            rel(m.area, 2.0 * (200.0 + 100.0 + 50.0)) < 1e-12,
            "area {}",
            m.area
        );
        let expect = frame.to_world(v3(0.0, 0.0, 2.5));
        assert!(
            m.centroid.distance(expect) < 1e-10,
            "centroid {:?}",
            m.centroid
        );
        let mesh = tessellate(&b, &MeshParams::default());
        assert!(mesh.is_watertight());
        assert!(rel(mesh.volume(), 1000.0) < 1e-10);
    }
}

#[test]
fn cylinder_is_exact_and_valid() {
    let (r, h) = (4.0, 10.0);
    for frame in [Frame::WORLD, tilted()] {
        let b = extrude(
            &frame,
            &Profile::circle(r, "side"),
            h,
            &ExtrudeNames::new("post"),
        )
        .unwrap();
        let rep = assert_valid(&b);
        assert_eq!(rep.genus, Some(0));
        let m = mass_props(&b);
        let v = PI * r * r * h;
        assert!(rel(m.volume, v) < 1e-12, "volume {} vs {v}", m.volume);
        assert!(
            rel(m.area, 2.0 * PI * r * r + 2.0 * PI * r * h) < 1e-12,
            "area {}",
            m.area
        );
        let mesh = tessellate(&b, &MeshParams::default());
        assert!(mesh.is_watertight(), "cylinder mesh not watertight");
        // Tessellation is an approximation; the exact answer comes from the B-rep.
        assert!(
            rel(mesh.volume(), v) < 1e-2,
            "mesh volume {}",
            mesh.volume()
        );
    }
}

#[test]
fn tube_has_genus_one() {
    let p = Profile::circle(10.0, "outer").with_hole(circle_loop(v2(0.0, 0.0), 6.0, "bore"));
    let b = extrude(&Frame::WORLD, &p, 8.0, &ExtrudeNames::new("tube")).unwrap();
    let rep = assert_valid(&b);
    assert_eq!(rep.genus, Some(1));
    let m = mass_props(&b);
    assert!(rel(m.volume, PI * (100.0 - 36.0) * 8.0) < 1e-12);
    // Bore faces the axis.
    let bore = b.faces_tagged("tube", Some("bore")).next().unwrap();
    let n = b.face_normal(bore, 0.0, 1.0);
    let p = b.surface_of(bore).eval(0.0, 1.0);
    assert!(n.dot(v3(p.x, p.y, 0.0)) < 0.0);
    assert!(tessellate(&b, &MeshParams::default()).is_watertight());
}

#[test]
fn rounded_box_and_slot_with_holes() {
    let p = Profile::rounded_rect(40.0, 30.0, 5.0)
        .with_hole(circle_loop(v2(-10.0, 0.0), 3.0, "hole"))
        .with_hole(Profile::slot(12.0, 4.0).outer.reversed());
    let b = extrude(&Frame::WORLD, &p, 6.0, &ExtrudeNames::new("plate")).unwrap();
    let rep = assert_valid(&b);
    assert_eq!(rep.genus, Some(2));
    let area = 40.0 * 30.0 - (4.0 - PI) * 25.0 - PI * 9.0 - (8.0 * 4.0 + PI * 4.0);
    let m = mass_props(&b);
    assert!(
        rel(m.volume, area * 6.0) < 1e-12,
        "volume {} vs {}",
        m.volume,
        area * 6.0
    );
    let (lo, hi) = b.bounds().unwrap();
    assert!(lo.distance(v3(-20.0, -15.0, 0.0)) < 1e-12 && hi.distance(v3(20.0, 15.0, 6.0)) < 1e-12);
    let mesh = tessellate(&b, &MeshParams::default());
    assert!(mesh.is_watertight());
}

#[test]
fn faces_carry_history_names() {
    let b = extrude(
        &Frame::WORLD,
        &Profile::rect(2.0, 2.0),
        1.0,
        &ExtrudeNames::new("body"),
    )
    .unwrap();
    let mut names: Vec<String> = b.faces.iter().map(|f| f.tag.to_string()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "body.bottom",
            "body.side(+x)",
            "body.side(+y)",
            "body.side(-x)",
            "body.side(-y)",
            "body.top"
        ]
    );
    // side(+x) faces +x.
    let f = b.faces_tagged("body", Some("side(+x)")).next().unwrap();
    assert!(b.face_normal(f, 0.5, 0.5).distance(Vec3::X) < 1e-12);
}

#[test]
fn bad_profiles_are_reported() {
    let open = Profile {
        outer: ProfileLoop {
            segs: vec![
                Seg::Line {
                    a: v2(0.0, 0.0),
                    b: v2(1.0, 0.0),
                    role: "a".into(),
                },
                Seg::Line {
                    a: v2(1.0, 0.0),
                    b: v2(1.0, 1.0),
                    role: "b".into(),
                },
            ],
        },
        holes: vec![],
    };
    let e = extrude(&Frame::WORLD, &open, 1.0, &ExtrudeNames::new("x")).unwrap_err();
    assert!(e.message.contains("not closed"), "{}", e.message);
    let e = extrude(
        &Frame::WORLD,
        &Profile::rect(1.0, 1.0),
        0.0,
        &ExtrudeNames::new("x"),
    )
    .unwrap_err();
    assert!(e.message.contains("height"), "{}", e.message);
}
