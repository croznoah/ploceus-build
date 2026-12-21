//! Booleans on a body carrying a marched crease: where two round tools (torus sections on
//! the rims of two crossing cylinders) meet, their intersection is a fitted spline, and
//! every later boolean meets it against its own edges. Checks the bodies stay valid with
//! the volumes adding up, and prints the time each step takes (`--nocapture`).

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::{PI, TAU};
use std::time::Instant;

fn cyl(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}
fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}

/// The material a round of radius `rho` takes off the top rim (radius `big`, height `h`) of
/// a cylinder on `at`: the corner square less the quarter disc, revolved about the axis.
fn round_tool(name: &str, at: Vec3, big: f64, h: f64, rho: f64) -> Body {
    let (r0, z0) = (big - rho, h - rho);
    let segs = vec![
        Seg::Line { a: v2(r0, h), b: v2(big + 0.5, h), role: "top".into() },
        Seg::Line { a: v2(big + 0.5, h), b: v2(big + 0.5, z0), role: "out".into() },
        Seg::Line { a: v2(big + 0.5, z0), b: v2(big, z0), role: "low".into() },
        Seg::Arc { c: v2(r0, z0), r: rho, a0: 0.0, sweep: PI / 2.0, role: "round".into() },
    ];
    revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).unwrap()
}

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams { chord_tol: 0.01, max_angle: 0.1 });
    assert!(m.is_watertight(), "mesh not watertight");
}

fn has_spline_edge(b: &Body) -> bool {
    b.edges.iter().any(|e| matches!(e.curve, ploceus_geom::Curve::Spline(_)))
}

#[test]
fn booleans_against_a_marched_crease() {
    let clock = Instant::now();
    let lap = |what: &str| eprintln!("{what}: {:.1} ms", clock.elapsed().as_secs_f64() * 1e3);
    let (h, rho) = (8.0, 1.2);
    let body = boolean(&cyl("a", v3(0.0, 0.0, 0.0), 18.1, h), &cyl("b", v3(24.0, 0.0, 0.0), 13.0, h), BoolOp::Union).unwrap();
    let ta = round_tool("ra", v3(0.0, 0.0, 0.0), 18.1, h, rho);
    let tb = round_tool("rb", v3(24.0, 0.0, 0.0), 13.0, h, rho);
    let both = boolean(&ta, &tb, BoolOp::Intersect).unwrap();
    valid(&both);
    assert!(has_spline_edge(&both), "the tools' meeting should be a fitted spline");
    lap("tools");
    let v0 = mass_props(&body).volume;
    let vb = mass_props(&both).volume;
    let mut cut = boolean(&body, &both, BoolOp::Subtract).unwrap();
    valid(&cut);
    assert!(has_spline_edge(&cut));
    let cut_vol = mass_props(&cut).volume;
    // The tools' common part lies partly outside the body (they reach past the rims).
    assert!(cut_vol < v0 && cut_vol > v0 - vb - 1e-6, "{cut_vol} vs {v0} - {vb}");
    lap("crease cut");
    // Further booleans across the crease, which runs from (15.30, +-9.66, 6.8) up to
    // (15.05, +-7.69, 8) on either side.
    let steps: Vec<(&str, Body, BoolOp)> = vec![
        ("pin", cyl("pin", v3(15.2, 8.9, -1.0), 0.5, h + 2.0), BoolOp::Subtract),
        ("slot", block("slot", v3(15.2, -8.9, h - 1.6), 2.0, 1.0, 3.0), BoolOp::Subtract),
        ("pad", block("pad", v3(15.0, 8.0, h - 1.0), 1.5, 1.0, 1.5), BoolOp::Union),
        ("notch", block("notch", v3(15.3, -9.7, 6.8), 1.0, 1.0, 1.0), BoolOp::Subtract),
        ("ring", cyl("ring", v3(0.0, 0.0, h - 0.3), 16.0, 1.0), BoolOp::Union),
    ];
    for (name, tool, op) in steps {
        let before = mass_props(&cut).volume;
        let vt = mass_props(&tool).volume;
        let next = boolean(&cut, &tool, op).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        valid(&next);
        let after = mass_props(&next).volume;
        // Both ways the change is at most the tool's own volume.
        assert!((after - before).abs() <= vt + 1e-6, "{name}: {before} -> {after} with a tool of {vt}");
        match op {
            BoolOp::Subtract => assert!(after <= before + 1e-6, "{name}"),
            _ => assert!(after >= before - 1e-6, "{name}"),
        }
        cut = next;
        lap(name);
    }
    assert!(has_spline_edge(&cut));
}
