//! Hang protection: a kernel operation run under a time budget stops soon after the budget
//! is spent and says so, instead of running on.

use ploceus_geom::{Frame, v3};
use ploceus_kernel::budget::within;
use ploceus_kernel::*;
use std::time::{Duration, Instant};

fn plate_and_pins(n: usize) -> (Body, Body) {
    let plate = extrude(&Frame::WORLD, &Profile::rect(200.0, 200.0), 5.0, &ExtrudeNames::new("plate")).unwrap();
    let mut pins: Option<Body> = None;
    for i in 0..n {
        for j in 0..n {
            let at = v3(-95.0 + 190.0 * i as f64 / (n - 1) as f64, -95.0 + 190.0 * j as f64 / (n - 1) as f64, -1.0);
            let c = extrude(&Frame::WORLD.offset(at), &Profile::circle(1.5, "side"), 7.0, &ExtrudeNames::new("pins")).unwrap();
            match &mut pins {
                None => pins = Some(c),
                Some(p) => ploceus_kernel::text::append(p, &c),
            }
        }
    }
    (plate, pins.unwrap())
}

#[test]
fn a_long_boolean_stops_at_its_budget_with_a_reason() {
    let (plate, pins) = plate_and_pins(24);
    // Unbudgeted it finishes (and is valid).
    let t = Instant::now();
    let full = boolean(&plate, &pins, BoolOp::Subtract).expect("builds without a budget");
    let full_time = t.elapsed();
    assert!(check(&full).is_valid());
    // With a budget a small fraction of that, it stops early.
    let limit = (full_time / 20).max(Duration::from_millis(1));
    let t = Instant::now();
    let (r, stop) = within(limit, || boolean(&plate, &pins, BoolOp::Subtract));
    let took = t.elapsed();
    let stop = stop.expect("the budget ran out");
    let e = r.expect_err("a stopped boolean is an error, never a half-made body");
    assert!(e.message.contains("time budget"), "{e}");
    assert!(stop.stage.contains("boolean"), "{}", stop.stage);
    assert!(took < full_time / 2 + Duration::from_millis(50), "stopped after {took:?} (full run {full_time:?}, budget {limit:?})");
    let msg = stop.error("the cut").message;
    assert!(msg.starts_with("the cut stopped after") && msg.contains(stop.stage), "{msg}");
}

#[test]
fn shell_and_blend_stop_too() {
    let b = extrude(&Frame::WORLD, &Profile::rounded_rect(40.0, 30.0, 4.0), 20.0, &ExtrudeNames::new("body")).unwrap();
    let top = b.faces.iter().position(|f| f.tag.role == "top").map(|i| FaceId(i as u32)).unwrap();
    let (r, stop) = within(Duration::ZERO, || shell(&b, 2.0, &[top], "hollow"));
    assert!(stop.is_some() && r.is_err(), "{r:?}");
    let edges: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).collect();
    let (r, stop) = within(Duration::ZERO, || blend(&b, &edges, BlendKind::Fillet, 1.0, "round"));
    assert!(stop.is_some() && r.is_err());
    // The same operations without a budget build.
    assert!(shell(&b, 2.0, &[top], "hollow").is_ok());
}
