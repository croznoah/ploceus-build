//! Features on free-form faces (a revolved spline, a smooth loft's side, a fillet's rolling-ball
//! face): where each lands, checked against the surface itself. A feature's top face is a
//! plane square to its axis, so its foot (the spot it was placed at) and its axis can be read
//! back from the built part and tested: the spot lies on the face, the axis is the face's
//! normal there, and the coordinates the line gave hold exactly.

use ploceus_eval::{Model, evaluate};
use ploceus_geom::{Surface, Vec3, v3};
use ploceus_kernel::{Body, FaceId};

const VASE: &str = "revolve(polygon([0, 0], [20, 0], spline([28, 25], [16, 50]), [12, 70], [0, 70]))";
const PEBBLE: &str = "loft(circle(d: 30), circle(d: 50), circle(d: 20), at: [0, 20, 40])";

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(ploceus_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, ploceus_kernel::check(b).problems);
        }
    }
    m
}
fn body(m: &Model) -> &Body {
    m.parts[0].body.as_ref().expect("body")
}
fn fails_with(src: &str, code: &str, want: &str) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(m.errors() > 0 && r.contains(code) && r.contains(want), "wanted {code} {want:?}:\n{r}");
}

/// The spot a feature `name` of height `h` stood on, and its axis: from its top face.
fn foot(b: &Body, name: &str, h: f64) -> (Vec3, Vec3) {
    let f = (0..b.faces.len()).map(|i| FaceId(i as u32)).find(|&f| b.faces[f.ix()].tag.feature == name && b.faces[f.ix()].tag.role == "top").expect("top face");
    let Surface::Plane { frame } = b.surface_of(f) else { panic!("top is flat") };
    let z = if b.faces[f.ix()].sense { frame.z } else { -frame.z };
    let (_, c) = ploceus_kernel::face_area_centroid(b, f);
    (c - z * h, z)
}

/// The nearest point of the base shape's free-form side to `p`, and its outward normal there.
fn on_side(base: &Body, p: Vec3) -> (Vec3, Vec3) {
    let mut best = (f64::INFINITY, Vec3::ZERO, Vec3::ZERO);
    for i in 0..base.faces.len() {
        let f = FaceId(i as u32);
        let s = base.surface_of(f);
        if !matches!(s, Surface::Spline(_)) {
            continue;
        }
        let Surface::Spline(sp) = s else { unreachable!() };
        let g = sp.project(p);
        let (u, v) = sp.newton_project(p, g.x, g.y);
        let q = s.eval(u, v);
        if q.distance(p) < best.0 {
            best = (q.distance(p), q, base.face_normal(f, u, v));
        }
    }
    (best.1, best.2)
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} != {b}");
}

/// A feature at `at` on the side of `shape`: its foot lies on the side, its axis along the
/// side's normal; returns the foot.
fn placed(shape: &str, face: &str, at: &str) -> Vec3 {
    let base = clean(&format!("part p material PLA {{\n  body = {shape}\n}}\n"));
    let m = clean(&format!("part p material PLA {{\n  body = {shape}\n  peg = add cylinder(d: 2, h: 3) on {face} at {at}\n}}\n"));
    let (p, z) = foot(body(&m), "peg", 3.0);
    let (q, n) = on_side(body(&base), p);
    assert!(p.distance(q) < 1e-6, "{at}: foot {p:?} is {} off the face", p.distance(q));
    assert!(z.cross(n).length() < 1e-6 && z.dot(n) > 0.0, "{at}: axis {z:?} is not the normal {n:?}");
    // Joined to the part (the foot sinks to meet the curved face).
    let r = rendered(&m, "");
    assert!(!r.contains("W0511") && !r.contains("W0526"), "{at}: {r}");
    p
}

#[test]
fn spots_on_a_revolved_spline() {
    for (a, z) in [(0.0, 30.0), (90.0, 20.0), (200.0, 45.0), (-30.0, 10.0), (135.0, 60.0)] {
        let p = placed(VASE, "body.side(2)", &format!("{{angle: {a}, z: {z}}}"));
        close(p.z, z, 1e-9, "height");
        let got = p.y.atan2(p.x).to_degrees();
        close((got - a + 540.0).rem_euclid(360.0) - 180.0, 0.0, 1e-7, "angle");
    }
    // One coordinate: at that height, on the side at angle 0 (+x), as on a cylinder.
    let p = placed(VASE, "body.side(2)", "{z: 33}");
    close(p.z, 33.0, 1e-9, "height");
    close(p.y, 0.0, 1e-9, "y");
    assert!(p.x > 0.0);
    // Two: the line along the third meets the face (the outer side of it).
    let p = placed(VASE, "body.side(2)", "{x: 8, z: 40}");
    close(p.x, 8.0, 1e-9, "x");
    close(p.z, 40.0, 1e-9, "z");
    // Three: the nearest point of the face, square below the point.
    let at = v3(-10.0, -30.0, 10.0);
    let p = placed(VASE, "body.side(2)", "{x: -10, y: -30, z: 10}");
    let (_, n) = on_side(&body(&clean(&format!("part p material PLA {{\n  body = {VASE}\n}}\n"))).clone(), p);
    assert!((at - p).cross(n).length() < 1e-6 * (at - p).length(), "the point is square out from its spot");
    // No `at`: the middle of the face, half way up at angle 0.
    placed(VASE, "body.side(2)", "{angle: 0}");
}

#[test]
fn spots_on_a_smooth_loft() {
    for (a, z) in [(0.0, 20.0), (90.0, 12.0), (250.0, 30.0)] {
        let p = placed(PEBBLE, "body.side", &format!("{{angle: {a}, z: {z}}}"));
        close(p.z, z, 1e-9, "height");
        close(((p.y.atan2(p.x).to_degrees() - a) + 540.0).rem_euclid(360.0) - 180.0, 0.0, 1e-7, "angle");
    }
    let p = placed(PEBBLE, "body.side", "{y: -20}");
    close(p.y, -20.0, 1e-9, "y");
}

#[test]
fn organic_details() {
    // Eyes, a nose and an ear on a revolved spline head; a knob and a dimple on a loft.
    let m = clean(&format!(
        "part cat material PLA {{\n  body = {VASE}\n  eyes = add sphere(d: 8) on body.side(2) at {{angle: -20, z: 45}}, {{angle: 20, z: 45}}\n  nose = cut sphere(d: 4) on body.side(2) at {{angle: 0, z: 38}}\n  ear = add cone(d1: 10, d2: 2, h: 8) on body.side(2) at {{angle: 0, z: 60}}\n}}\n"
    ));
    let b = body(&m);
    // The ear stands where it was asked even after the nose cut the seam at angle 0.
    let (p, _) = foot(b, "ear", 8.0);
    assert!(p.x > 10.0 && p.y.abs() < 1e-6, "ear at {p:?}");
    // An eye centred on the face: the add and the cut of the same ball agree with its volume.
    let at = "on body.side(2) at {angle: 70, z: 30}";
    let v = |op: &str| ploceus_kernel::mass_props(body(&clean(&format!("part p material PLA {{\n  body = {VASE}\n  e = {op} sphere(d: 9) {at}\n}}\n")))).volume;
    let ball = 4.0 / 3.0 * std::f64::consts::PI * 4.5f64.powi(3);
    close(v("add") - ball, v("cut"), 1e-6 * v("cut"), "add - ball = cut");
    let m = clean(&format!("part p material PLA {{\n  body = {PEBBLE}\n  knob = add sphere(d: 12) on body.side at {{angle: 90, z: 20}}\n  dent = cut cylinder(d: 6, depth: 2) on body.side at {{y: -20}}\n}}\n"));
    assert!(ploceus_kernel::mass_props(body(&m)).volume > 0.0);
    // On a fillet's rolling-ball face: a vent through the round.
    clean("part p material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet body.top.edges(along: x) 6\n  vent = cut cylinder(d: 2) on r.face at {x: 5, y: 12} through wall\n}\n");
}

#[test]
fn refusals_say_where_the_face_is() {
    fails_with(&format!("part p material PLA {{\n  body = {VASE}\n  e = add sphere(d: 4) on body.side(2) at {{x: 200, z: 30}}\n}}\n"), "E0536", "the face spans");
    fails_with(&format!("part p material PLA {{\n  body = {VASE}\n  e = add sphere(d: 4) on body.side(2) at {{lat: 30}}\n}}\n"), "E0535", "x, y, z");
    fails_with(&format!("part p material PLA {{\n  body = {VASE}\n  e = add sphere(d: 4) on body.side(2) at {{angle: 10, x: 3}}\n}}\n"), "E0537", "not both");
    fails_with(&format!("part p material PLA {{\n  body = {VASE}\n  e = cut pocket(inset: 2, depth: 2) on body.side(2)\n}}\n"), "E0534", "pocket");
    fails_with(&format!("part p material PLA {{\n  body = {VASE}\n  e = add box(5, 5, h: 3) on body.top up_to body.side(2)\n}}\n"), "E0516", "flat face");
}
