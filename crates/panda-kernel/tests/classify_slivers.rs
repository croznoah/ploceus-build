//! Sub-face classification of slivers (`Fuse::classify`, `Fuse::settle`): a cylinder standing
//! 1e-4 mm proud of a larger one leaves crescents 1e-4 mm wide in the caps and the side. Every
//! centroid of a crescent's sampled triangulation lay within the 1e-5 mm tolerance of the big
//! cap's edge, so the crescent counted as on that cap and its piece of the union was lost
//! (four open edges); with the operands swapped it built. Now each probe is taken at the
//! point of the strip with the most room, and a sliver too thin to be sure of takes its class
//! from the patch it belongs to across non-section edges.
//!
//! The cases are near 0xa001 1465 and 4511 from the nightly fuzz, each run both ways round
//! and turned about a tilted axis, against closed-form volumes.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::*;
use panda_geom::{Frame, Vec3};
use panda_kernel::{Body, BoolOp, boolean, mass_props};
use std::f64::consts::PI;

/// Area common to two discs of radii `r1`, `r2` whose centres are `d` apart (they cross).
fn lens(r1: f64, r2: f64, d: f64) -> f64 {
    let a1 = ((d * d + r1 * r1 - r2 * r2) / (2.0 * d * r1)).acos();
    let a2 = ((d * d + r2 * r2 - r1 * r1) / (2.0 * d * r2)).acos();
    let k = ((-d + r1 + r2) * (d + r1 - r2) * (d - r1 + r2) * (d + r1 + r2)).sqrt();
    r1 * r1 * a1 + r2 * r2 * a2 - 0.5 * k
}

fn turned(b: &Body) -> Body {
    let z = Vec3 { x: 0.3, y: -0.2, z: 1.0 }.normalized();
    b.placed(&Frame::new(Vec3 { x: 0.37, y: -1.21, z: 0.83 }, z, Vec3::X))
}

/// The two crossing cylinders (same height, same base) both ways round and turned: every
/// operation valid, with the closed-form volume.
fn check_crossing_cylinders(name: &str, ca: Vec3, ra: f64, cb: Vec3, rb: f64, h: f64) {
    let (a0, b0) = (Shape::Cyl { at: ca, r: ra, h }.body("a").unwrap(), Shape::Cyl { at: cb, r: rb, h }.body("b").unwrap());
    let d = ((cb.x - ca.x).powi(2) + (cb.y - ca.y).powi(2)).sqrt();
    let l = lens(ra, rb, d);
    let (va, vb) = (PI * ra * ra * h, PI * rb * rb * h);
    let mut bad = Vec::new();
    for turn in [false, true] {
        let (a, b) = if turn { (turned(&a0), turned(&b0)) } else { (a0.clone(), b0.clone()) };
        for swap in [false, true] {
            let (x, y, vx) = if swap { (&b, &a, vb) } else { (&a, &b, va) };
            for (op, want) in [(BoolOp::Union, va + vb - l * h), (BoolOp::Intersect, l * h), (BoolOp::Subtract, vx - l * h)] {
                let what = format!("{name} {op:?}{}{}", if swap { " swapped" } else { "" }, if turn { " turned" } else { "" });
                match boolean(x, y, op) {
                    Err(e) => bad.push(format!("{what}: refused: {e}")),
                    Ok(r) => {
                        if let Err(e) = valid(&r) {
                            bad.push(format!("{what}: {e}"));
                        }
                        let v = mass_props(&r).volume;
                        // Exact up to round-off (the crescent alone is 5.5e-5 mm3 of a 1767 mm3 union).
                        if (v - want).abs() > 1e-9 * (va + vb) {
                            bad.push(format!("{what}: volume {v:.12} vs exact {want:.12}"));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn near_1465_crescent_union_is_closed() {
    check_crossing_cylinders("near 0xa001 1465", Vec3 { x: -5.0, y: 5.0, z: 0.0 }, 7.5, Vec3 { x: -5.0, y: 8.5001, z: 0.0 }, 4.0, 10.0);
}

#[test]
fn near_4511_crescent_union_is_closed() {
    check_crossing_cylinders(
        "near 0xa001 4511",
        Vec3 { x: 2.5, y: -2.5, z: 0.0 },
        7.5,
        Vec3 { x: 5.1770241397144385, y: -0.24517367289935743, z: 0.0 },
        4.0,
        10.0,
    );
}

/// Thinner and thicker crescents round the same pair: from 3e-5 mm proud (three tolerances)
/// to 1e-2 mm, each way round.
#[test]
fn crescents_of_every_width_classify_alike() {
    for proud in [3e-5, 5e-5, 1e-4, 3e-4, 1e-3, 1e-2] {
        check_crossing_cylinders(&format!("proud {proud}"), Vec3 { x: 0.0, y: 0.0, z: 0.0 }, 7.5, Vec3 { x: 0.0, y: 3.5 + proud, z: 0.0 }, 4.0, 10.0);
    }
}
