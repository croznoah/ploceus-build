//! Deformations (`ploceus_kernel::deform`): bend, twist, bulge and wrapping onto curved faces.
//! Each is checked against a closed form (volume a bend or twist keeps, a bulge's volume
//! integral, a wrapped layer's annular volume), for validity of the solid and of its export
//! mesh, and for booleans that follow on the deformed faces.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::deform::{Bend, Bulge, FIT_TOL, Twist, Wrap, deform};
use ploceus_kernel::validate::validate_mesh;
use ploceus_kernel::*;
use std::f64::consts::{FRAC_PI_2, PI};
use ploceus_kernel_testmods::timing;

fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}
fn cyl(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}
fn valid(b: &Body) {
    let v = validate(b);
    assert!(v.is_valid(), "{:?}", v.problems);
    let m = validate_mesh(&tessellate(b, &MeshParams { chord_tol: 0.005, max_angle: 0.1 }), Some(b));
    assert!(m.is_valid(), "{:?}", m.problems);
}

#[test]
fn bent_plate_with_holes_keeps_its_volume() {
    // A plate 80 x 20 x 4 (mid-plane z = 2), two holes in the part that bends.
    let mut p = block("plate", v3(40.0, 0.0, 0.0), 80.0, 20.0, 4.0);
    for x in [36.0, 46.0] {
        p = boolean(&p, &cyl("hole", v3(x, 0.0, -1.0), 2.5, 6.0), BoolOp::Subtract).unwrap();
    }
    let v0 = mass_props(&p).volume;
    let bend = Bend { along: Vec3::X, toward: Vec3::Z, start: v3(30.0, 0.0, 2.0), radius: 12.0, angle: FRAC_PI_2 };
    let slow = timing::starved();
    let t = std::time::Instant::now();
    let (b, rep) = deform(&p, &bend, FIT_TOL).unwrap();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    // Symmetric about the neutral layer: the volume is kept exactly.
    let v1 = mass_props(&b).volume;
    assert!((v1 - v0).abs() < 1e-6 * v0, "{v0} {v1} {rep:?}");
    valid(&b);
    // The far end stands up: x of the outer face of the upright run is 30 + 12 + 2.
    let (_, hi) = b.bounds().unwrap();
    assert!((hi.x - 44.0).abs() < 1e-6, "{hi:?}");
    assert!(ms < timing::scale(3000.0, slow), "{ms} ms");
    // The hole walls in the bend follow it (fitted), the layers are exact cylinders.
    assert!(b.surfaces.iter().filter(|s| matches!(s, ploceus_geom::Surface::Cylinder { radius, .. } if (*radius - 10.0).abs() < 1e-9 || (*radius - 14.0).abs() < 1e-9)).count() >= 2);
}

#[test]
fn twisted_bar_can_be_cut_afterwards() {
    let bar = block("bar", v3(0.0, 0.0, 0.0), 12.0, 12.0, 60.0);
    let tw = Twist { centre: Vec3::ZERO, along: Vec3::Z, s0: 10.0, s1: 50.0, angle: PI / 2.0 };
    let (b, rep) = deform(&bar, &tw, FIT_TOL).unwrap();
    assert!(rep.max_error <= 1e-6, "{rep:?}");
    // A twist turns each slice rigidly: the volume is kept.
    let v0 = mass_props(&bar).volume;
    let v1 = mass_props(&b).volume;
    assert!((v1 - v0).abs() < 1e-6 * v0, "{v0} {v1}");
    valid(&b);
    // A hole drilled across the twisted part.
    let drill = extrude(&Frame::new(v3(-20.0, 0.0, 30.0), Vec3::X, Vec3::Y), &Profile::circle(2.0, "bore"), 40.0, &ExtrudeNames::new("drill")).unwrap();
    let cut = boolean(&b, &drill, BoolOp::Subtract).unwrap();
    valid(&cut);
    assert!(mass_props(&cut).volume < v1 - 1.0);
}

#[test]
fn bulged_and_pinched_cylinders_match_the_volume_integral() {
    // k(s) = 1 + a sin^2(pi s / H): V = pi r^2 H (1 + a + 3 a^2 / 8).
    for amount in [2.0, -3.0] {
        let c = cyl("c", Vec3::ZERO, 10.0, 30.0);
        let bu = Bulge { centre: Vec3::ZERO, along: Vec3::Z, s0: 0.0, s1: 30.0, amount, reach: 10.0 };
        let (d, _) = deform(&c, &bu, FIT_TOL).unwrap();
        let a: f64 = amount / 10.0;
        let exact = PI * 100.0 * 30.0 * (1.0 + a + 3.0 * a * a / 8.0);
        let v = mass_props(&d).volume;
        assert!((v - exact).abs() < 1e-6 * exact, "{amount}: {v} {exact}");
        valid(&d);
    }
}

#[test]
fn bulge_over_part_of_a_box_is_valid() {
    let b = block("b", Vec3::ZERO, 20.0, 20.0, 40.0);
    let bu = Bulge { centre: Vec3::ZERO, along: Vec3::Z, s0: 10.0, s1: 30.0, amount: 3.0, reach: 10.0 };
    let (d, rep) = deform(&b, &bu, FIT_TOL).unwrap();
    valid(&d);
    // Faces outside the swelling stay exact planes.
    assert!(rep.exact_faces >= 6, "{rep:?}");
    let (lo, hi) = d.bounds().unwrap();
    assert!((hi.x - 13.0).abs() < 1e-3 && (lo.x + 13.0).abs() < 1e-3, "{lo:?} {hi:?}");
}

#[test]
fn text_wrapped_round_a_cylinder_engraves_it() {
    let body = cyl("mug", Vec3::ZERO, 20.0, 40.0);
    let outline = text::outline(text::bundled(false), "PLOCEUS", &text::TextStyle { size: 8.0, spacing: 0.0, align: text::Align::Center }).unwrap();
    // The placement on the side facing +x, half way up: x round the axis, y up, z out.
    let place = Frame { origin: v3(20.0, 0.0, 20.0), x: Vec3::Y, y: Vec3::Z, z: Vec3::X };
    let flat = text::solid(&outline, &place, -0.6, 1.1, &ExtrudeNames { feature: "label", top: "opening", bottom: "floor" }).unwrap();
    let wr = Wrap::Cylinder { frame: place, axis: Frame::WORLD, radius: 20.0 };
    let slow = timing::starved();
    let t = std::time::Instant::now();
    let (cutter, rep) = deform(&flat, &wr, FIT_TOL).unwrap();
    let cut = boolean(&body, &cutter, BoolOp::Subtract).unwrap();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    valid(&cut);
    // The floors of the letters are one exact cylinder 0.6 under the surface.
    let floors: Vec<_> = cut.faces.iter().enumerate().filter(|(_, f)| f.tag.feature == "label" && f.tag.role == "floor").collect();
    assert!(!floors.is_empty());
    for (i, _) in &floors {
        match cut.surface_of(FaceId(*i as u32)) {
            ploceus_geom::Surface::Cylinder { radius, .. } => assert!((radius - 19.4).abs() < 1e-9, "{radius}"),
            s => panic!("floor on {}", s.kind()),
        }
    }
    // Engraving 0.6 deep removes about the letters' area times 0.6 (a little less inside the curve).
    let area = text::solid(&outline, &Frame::WORLD, 0.0, 1.0, &ExtrudeNames::new("a")).map(|b| mass_props(&b).volume).unwrap();
    let removed = mass_props(&body).volume - mass_props(&cut).volume;
    let expect = area * 0.6 * (1.0 - 0.3 / 20.0);
    assert!((removed - expect).abs() < 1e-3 * expect, "{removed} {expect} {rep:?}");
    assert!(ms < timing::scale(3000.0, slow), "{ms} ms");
}

#[test]
fn logo_on_a_dome_keeps_its_depth_everywhere() {
    // A rounded badge embossed 1 mm on a ball of radius 25, at its top.
    let segs = vec![
        Seg::Arc { c: v2(0.0, 0.0), r: 25.0, a0: -PI / 2.0, sweep: PI, role: "ball".into() },
        Seg::Line { a: v2(0.0, 25.0), b: v2(0.0, -25.0), role: "axis".into() },
    ];
    let sphere = revolve(&Frame::WORLD, &Profile { outer: ProfileLoop { segs }, holes: vec![] }, 2.0 * PI, &RevolveNames::new("dome")).unwrap();
    let place = Frame { origin: v3(0.0, 0.0, 25.0), x: Vec3::X, y: Vec3::Y, z: Vec3::Z };
    let ring = extrude(&place.offset(v3(0.0, 0.0, -0.5)), &Profile::rounded_rect(14.0, 8.0, 3.0), 1.5, &ExtrudeNames::new("logo")).unwrap();
    let wr = Wrap::Sphere { frame: place, centre: Vec3::ZERO, radius: 25.0 };
    let (tool, _) = deform(&ring, &wr, FIT_TOL).unwrap();
    // Its top is an exact sphere of radius 26.
    assert!(tool.surfaces.iter().any(|s| matches!(s, ploceus_geom::Surface::Sphere { radius, .. } if (radius - 26.0).abs() < 1e-9)));
    let joined = boolean(&sphere, &tool, BoolOp::Union).unwrap();
    valid(&joined);
}
