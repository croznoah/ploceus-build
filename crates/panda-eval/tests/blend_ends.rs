//! Fillets and chamfers whose edges end on a face they run into (a rib against a round body,
//! a tab chamfer ending in a bore, a ledge into a rounded corner, a fillet running on into a
//! tangent face): each end is cut by that face's own surface. Before, each refused (E0904 "a
//! step where a round's edge stops short", or E0520).

use panda_eval::{Model, evaluate, evaluate_in};
use std::f64::consts::PI;

fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    panda_kernel::mass_props(p.body.as_ref().expect("body")).volume
}
fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b}");
}
/// No errors, every solid valid.
fn clean(m: &Model) {
    let r: Vec<_> = m.diags.iter().filter(|d| d.code.starts_with('E')).map(|d| (d.code, d.message.clone())).collect();
    assert_eq!(m.errors(), 0, "{r:?}");
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(panda_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, panda_kernel::check(b).problems);
        }
    }
}
/// Simpson's rule over [a, b].
fn integral(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let n = 2000;
    let h = (b - a) / n as f64;
    (0..=n).map(|i| f(a + i as f64 * h) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * h / 3.0
}
fn corpus(path: &str) -> Model {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus").join(path);
    let src = std::fs::read_to_string(&p).expect("the corpus design is there");
    evaluate_in(&src, p.parent())
}

/// A rib's top edge runs into a round body: the fillet ends on the cylinder, cut by it, and
/// removes exactly the corner section swept up to the cylinder.
#[test]
fn a_rib_fillet_ends_on_a_round_body() {
    let src = "part p {\n  body = cylinder(d: 40, h: 30)\n  rib = add box(6, 20, h: 10) at {x: 0, y: -25, z: 10}\n  r = fillet edges(rib.top, rib.side(+x)) 1.5\n}\n";
    let m = evaluate(src);
    clean(&m);
    let r = 1.5;
    // At x the corner is h(x) tall and runs from y = -35 to the cylinder at -sqrt(400 - x^2).
    let cut = integral(3.0 - r, 3.0, |x| (r - (r * r - (x - (3.0 - r)).powi(2)).max(0.0).sqrt()) * (35.0 - (400.0 - x * x).sqrt()));
    // The rib outside the cylinder: y from -35 up to the cylinder, 10 tall.
    let rib = integral(-3.0, 3.0, |x| 35.0 - (400.0 - x * x).sqrt()) * 10.0;
    close(volume(&m, "p"), PI * 400.0 * 30.0 + rib - cut, 1e-6);
}

/// Every top edge of the rib: the corners where they meet are mitred, the two long edges end
/// on the cylinder.
#[test]
fn a_rib_rounded_all_round_ends_on_a_round_body() {
    let src = "part p {\n  body = cylinder(d: 40, h: 30)\n  rib = add box(6, 20, h: 10) at {x: 0, y: -25, z: 10}\n  r = fillet edges(rib.top, rib) 1.5\n}\n";
    let m = evaluate(src);
    clean(&m);
    assert!(volume(&m, "p") < PI * 400.0 * 30.0 + 6.0 * 10.0 * 20.0);
}

/// A ledge's top edges run into the rounded corners of the box it stands against: tangent
/// walls, cut with no run-on.
#[test]
fn a_ledge_fillet_ends_in_a_rounded_corner() {
    let src = "part p {\n  body = rounded_box(60, 40, h: 40, r: 6)\n  ledge = add box(60, 15, h: 10) at {x: 0, y: -25, z: 0}\n  r = fillet edges(ledge.top, ledge) 2\n}\n";
    let m = evaluate(src);
    clean(&m);
}

/// A rounded dish's rim, inside and out, away from the origin: the straight rounds meet the
/// corner rounds tangent, on a shared end plane (the boolean used to find a bogus piece where
/// they touch). Pappus for the corners: the removed section has area (1 - pi/4) r^2.
#[test]
fn a_dish_rim_rounds_inside_and_out() {
    let src = "part d {\n  body = rounded_box(44, 44, h: 20, r: 8) at {x: 82.5, y: -27.5, z: 14}\n  hollow = shell body.top 2\n  rim = fillet body.top.edges 0.8\n}\n";
    let m = evaluate(src);
    clean(&m);
    let rr = |w: f64, r: f64| w * w - (4.0 - PI) * r * r;
    let a = (1.0 - PI / 4.0) * 0.64;
    // Straight runs 4 x 28 outside and in; the corners a full turn each, at radii 8 - c and
    // 6 + c, which sum to 14 whatever the centroid's inset c.
    let rim = a * (224.0 + 2.0 * PI * 14.0);
    close(volume(&m, "d"), rr(44.0, 8.0) * 20.0 - rr(40.0, 6.0) * 18.0 - rim, 1e-6);
}

/// A fillet round a box's foot runs on, tangent, into the round blend of an ear added at its
/// side: those faces only touch there.
#[test]
fn a_foot_fillet_runs_on_into_a_tangent_ear_round() {
    let src = "part p {\n  body = rounded_box(75, 55, h: 18, r: 5)\n  ears = add box(20, 4, h: 14) on body.side(+x, -x) at {z: 2}\n  ear_r = fillet ears.edges(along: z) 4\n  base_r = fillet edges(body.bottom, body) 2\n}\n";
    let m = evaluate(src);
    clean(&m);
}

/// The corpus designs that refused: each builds valid now.
#[test]
fn corpus_blends_that_ended_on_faces_build() {
    for path in [
        "runs/ho-opus/o-edit-mug.panda",
        "runs/ho-opus/o-headphones.panda",
        "runs/hb1-sonnet/h-edit-organizer.panda",
        "runs/hb2-opus/h-edit-enclosure.panda",
        "runs/hb6-sonnet/h-edit-organizer.panda",
        "runs/fi1/x-split-edit/design.panda",
    ] {
        let m = corpus(path);
        let r: Vec<_> = m.diags.iter().filter(|d| d.code.starts_with('E')).map(|d| (d.code, d.message.clone())).collect();
        assert_eq!(m.errors(), 0, "{path}: {r:?}");
        for p in &m.parts {
            if let Some(b) = &p.body {
                assert!(panda_kernel::check(b).problems.is_empty(), "{path} {}: {:?}", p.name, panda_kernel::check(b).problems);
            }
        }
    }
}

/// A fillet too big for the gap between two walls still refuses, and says the largest size
/// that fits there.
#[test]
fn a_fillet_with_no_room_says_the_largest_that_fits() {
    let m = corpus("runs/b6/h-edit-organizer.panda");
    let d = m.diags.iter().find(|d| d.code == "E0520" && d.message.contains("zero thickness")).expect("the fillet still has no room");
    let fix = d.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("(just under 1 mm)"), "{fix}");
}
