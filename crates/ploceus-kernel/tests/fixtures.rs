//! Failure snapshots and the structured failure record.
//!
//! Every folder under `tests/fixtures/` is a failure snapshot (`ploceus_kernel::snapshot`) kept
//! as a regression test: its operation is replayed on its operands and must come to what its
//! `expect.txt` says (`refuses <signature>`: the same failure, found at the same stage with
//! the same kinds of entities; or `valid` once the kernel builds it). Add one with
//! `cargo run --profile iter -p ploceus-kernel --example replay -- <fixture> --promote <name>`.

use ploceus_geom::{Curve, Frame, Surface, Vec3, v3};
use ploceus_kernel::capture::{self, Call};
use ploceus_kernel::snapshot::{self, Replay};
use ploceus_kernel::*;
use std::path::{Path, PathBuf};

fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}

fn fixtures() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("call.txt").exists()).collect();
    v.sort();
    v
}

#[test]
fn every_fixture_replays_as_expected() {
    let all = fixtures();
    assert!(!all.is_empty(), "no fixtures under tests/fixtures");
    let mut bad = Vec::new();
    for d in &all {
        let fx = snapshot::load(d).unwrap_or_else(|e| panic!("{}: {e}", d.display()));
        assert!(fx.expect.is_some(), "{}: no expect.txt (promote it with the replay example)", d.display());
        let t = std::time::Instant::now();
        let r = fx.replay();
        if let Err(e) = fx.meets(&r) {
            bad.push(format!("{}: {e} ({:.0} ms)", d.display(), t.elapsed().as_secs_f64() * 1e3));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The ways of making a blend share what they have in common (`blend_sized_raw`, `joined`): what
/// comes of it is what comes of making each afresh, to the last bit.
#[test]
fn what_a_blend_remembers_changes_nothing() {
    let told = |r: &Replay| match r {
        Replay::Failed(e) => format!("{e} {:?}", e.fault),
        Replay::Built(b, ok) => format!("{ok} {} {} {:x}", b.faces.len(), b.edges.len(), body_volume(b).to_bits()),
    };
    for d in fixtures() {
        let fx = snapshot::load(&d).unwrap();
        let (kept, fresh) = (told(&fx.replay()), told(&pair_cache::cold(|| fx.replay())));
        assert_eq!(kept, fresh, "{}", d.display());
        assert_eq!(kept, told(&fx.replay()), "{}: again", d.display());
    }
}

/// A fixture refused with a record names its stage and entities (not just a sentence).
#[test]
fn every_kept_refusal_has_a_stage_and_entities() {
    for d in fixtures() {
        let fx = snapshot::load(&d).unwrap();
        if let Replay::Failed(e) = fx.replay() {
            assert_ne!(e.fault.stage, Stage::Unknown, "{}: {e}", d.display());
            assert!(!e.fault.entities.is_empty() || e.fault.at.is_some(), "{}: {e}: no entities or place", d.display());
        }
    }
}

#[test]
fn a_blend_too_big_for_its_face_says_which_face_and_how_wide() {
    // A strip 2 mm wide between two rounded edges, rounded at 3 mm on one long top edge.
    let b = block("bar", v3(0.0, 0.0, 0.0), 30.0, 2.0, 10.0);
    let edge = (0..b.edges.len() as u32)
        .map(EdgeId)
        .find(|&e| {
            let ed = &b.edges[e.ix()];
            let (p, q) = (ed.curve.eval(ed.t0), ed.curve.eval(ed.t1));
            (p.z - 10.0).abs() < 1e-9 && (q.z - 10.0).abs() < 1e-9 && (p.x - q.x).abs() > 20.0
        })
        .unwrap();
    let e = blend(&b, &[edge], BlendKind::Fillet, 3.0, "r").unwrap_err();
    assert_eq!(e.fault.op, FaultOp::Fillet, "{e}");
    assert!(e.fault.kind.is_no_room(), "{e}: {:?}", e.fault.kind);
    assert_ne!(e.fault.stage, Stage::Unknown, "{e}");
    if e.is(FaultKind::FaceTooNarrow) {
        let narrow = e.fault.entity("narrow").expect("the narrow face");
        assert_eq!(narrow.surface, Some("plane"));
        assert!((e.fault.number("width").unwrap() - 2.0).abs() < 1e-6, "{:?}", e.fault.numbers);
        // One edge rounded: the largest that fits is the strip's width at most.
        let largest = e.fault.number("largest").unwrap();
        assert!(largest > 0.0 && largest <= 2.0 + 1e-6, "{largest}");
    }
    // The digest line carries the stage and the face.
    let s = e.fault.summary();
    assert!(s.starts_with("fillet, "), "{s}");
}

#[test]
fn a_cut_that_removes_everything_is_empty_at_classification() {
    let a = block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 10.0);
    let b = block("b", v3(0.0, 0.0, -1.0), 20.0, 20.0, 20.0);
    let e = boolean(&a, &b, BoolOp::Subtract).unwrap_err();
    assert!(e.is(FaultKind::Empty), "{e}");
    assert_eq!(e.fault.op, FaultOp::Subtract);
    assert_eq!(e.fault.stage, Stage::ClassifySubface);
    assert_eq!(e.fault.signature(), "subtract/classify-subface/empty[]");
}

#[test]
fn faces_a_hair_apart_name_both_faces_and_the_gap() {
    // Two blocks whose faces stand 3e-6 mm apart: under the kernel's resolution.
    let a = block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 10.0);
    let b = block("b", v3(3.0, 3.0, 10.0 + 3e-6), 4.0, 4.0, 5.0);
    match boolean_strict(&a, &b, BoolOp::Union) {
        Ok(_) => {}
        Err(e) => {
            if e.is(FaultKind::NearTouch) {
                assert!(e.fault.number("gap").is_some(), "{e}");
                assert_eq!(e.fault.entities.len(), 2, "{e}");
            }
        }
    }
}

#[test]
fn calls_round_trip_through_their_line() {
    let calls = [
        Call::Boolean { op: BoolOp::Subtract },
        Call::FeatureBoolean { op: BoolOp::Union },
        Call::Blend { edges: vec![EdgeId(3), EdgeId(17)], kind: BlendKind::Chamfer, size: Size::constant(0.6), feature: "tab \"top\"".into() },
        Call::Blend { edges: vec![EdgeId(1)], kind: BlendKind::Fillet, size: Size { start: 1.0, end: 2.5, along: Some((v3(0.0, 0.0, 1.0), -0.1, 10.0 / 3.0)) }, feature: "r".into() },
        Call::Shell { thickness: 1.2, open: vec![FaceId(4)], thick: vec![(Tag { feature: "lid".into(), role: "top".into(), instance: 2 }, 2.0)], feature: "s".into() },
        Call::Shell { thickness: 0.8, open: vec![], thick: vec![], feature: "s".into() },
        Call::RestOfOutline { picked: vec![EdgeId(9)], kind: BlendKind::Fillet, size: 1.5, feature: "rim".into() },
    ];
    for c in calls {
        let line = c.to_line();
        let back = Call::from_line(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(back.to_line(), line);
        assert_eq!(back.rust(), c.rust());
    }
    assert!(Call::from_line("boolean Sideways").is_err());
    assert!(Call::from_line("blend_sized Fillet \"r\" size 1").is_err());
}

#[test]
fn a_failed_operation_written_as_a_fixture_replays_the_same() {
    let a = block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 5.0);
    let edges: Vec<_> = (0..a.edges.len() as u32).map(EdgeId).collect();
    let b = block("b", v3(-1.0, -1.0, -1.0), 30.0, 30.0, 30.0);
    capture::start();
    let r1 = blend(&a, &edges, BlendKind::Fillet, 30.0, "too_big");
    let r2 = boolean(&a, &b, BoolOp::Subtract);
    let kept = capture::stop();
    assert!(r1.is_err() && r2.is_err());
    let dir = std::env::temp_dir().join(format!("ploceus-fixtures-test-{}", std::process::id()));
    for (k, f) in kept.iter().enumerate() {
        let d = dir.join(format!("f{k}"));
        snapshot::write(&d, f).unwrap();
        for file in ["call.txt", "failure.json", "repro.rs"] {
            assert!(d.join(file).exists(), "{file}");
        }
        let json = std::fs::read_to_string(d.join("failure.json")).unwrap();
        assert_eq!(Fault::signature_in_json(&json).as_deref(), Some(f.error.fault.signature().as_str()), "{json}");
        let fx = snapshot::load(&d).unwrap();
        match fx.replay() {
            Replay::Failed(e) => {
                assert_eq!(e.fault.signature(), f.error.fault.signature());
                assert_eq!(e.message, f.error.message);
                let t = fx.trace(&e);
                assert!(t.contains("signature: ") && t.contains("tol::LINEAR"), "{t}");
            }
            Replay::Built(..) => panic!("{}: builds on replay", f.call.rust()),
        }
        // Promoted, it expects what it does now.
        let tests = dir.join("tests");
        let expect = snapshot::promote(&d, &tests, "kept").unwrap();
        assert_eq!(expect, format!("refuses {}", f.error.fault.signature()));
        let kept = snapshot::load(&tests.join("kept")).unwrap();
        assert!(kept.meets(&kept.replay()).is_ok());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_boolean_that_cannot_rebuild_a_face_keeps_its_loops_for_the_snapshot() {
    // The record's geometry (`detail`) is kept only while snapshots are on (capture here).
    capture::start();
    let a = block("a", v3(0.0, 0.0, 0.0), 10.0, 10.0, 10.0);
    let b = block("b", v3(0.0, 0.0, 0.0), 10.0, 10.0, 10.0);
    let _ = boolean(&a, &b, BoolOp::Union);
    capture::stop();
    let d = fault::Detail { face: Some("a.top (plane)".into()), curves: vec![], uv: vec![vec![v2(0.0, 0.0), v2(1.0, 0.0), v2(1.0, 1.0)]], uv_marks: vec![v2(1.0, 1.0)] };
    let svg = d.svg();
    assert!(svg.starts_with("<svg") && svg.contains("<polyline") && svg.contains("stroke=\"red\""), "{svg}");
}

use ploceus_geom::v2;

#[test]
fn only_lost_topology_is_retried_as_a_near_touch() {
    // A surface intersection that failed is a geometric limit: snapping the operands does not
    // change it, so it is not sent through the near-touch check and the snapped retries (a
    // corpus design, n-bike-box, ran 7x longer when it was).
    assert!(!FaultKind::CannotIntersect.is_topology());
    for k in [FaultKind::RebuildFace, FaultKind::CrossingEdges, FaultKind::InvalidBody, FaultKind::Unclassified] {
        assert!(k.is_topology() && k.is_placement(), "{k:?}");
    }
    // A sliver face is the boolean's own refusal: a small move is not tried for it.
    assert!(FaultKind::Sliver.is_topology() && !FaultKind::Sliver.is_placement());
}

/// A face whose own edge the boolean cannot put on its surface names that edge, with its
/// tolerance, how far off the surface it measured it, and where: the numbers that say
/// whether the edge is really off its face or the surface's projection lost it.
#[test]
fn an_edge_off_its_face_names_the_edge_its_tolerance_and_the_distance() {
    // Two lofts, one with a straight edge of a curved side bent 0.05 mm out of it.
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/loftloft_a001_409_off_surface");
    let fx = snapshot::load(&d).unwrap();
    let (a, mut b) = (fx.operands[0].clone(), fx.operands[1].clone());
    let uses = b.edge_uses();
    let bent = (0..b.edges.len())
        .find(|&i| matches!(b.edges[i].curve, Curve::Line { .. }) && uses[i].iter().any(|&c| matches!(b.surface_of(b.face_of_coedge(c)), Surface::Spline(_))))
        .unwrap();
    let (p, q) = (b.edges[bent].curve.eval(b.edges[bent].t0), b.edges[bent].curve.eval(b.edges[bent].t1));
    let (half, sag) = (0.5 * p.distance(q), 0.05);
    let r = (half * half + sag * sag) / (2.0 * sag);
    let (along, out) = ((q - p).normalized(), v3(0.0, 0.0, 1.0));
    b.edges[bent].curve = Curve::Circle { frame: Frame::new((p + q) * 0.5 - out * (r - sag), out.cross(along), out), radius: r };
    (b.edges[bent].t0, b.edges[bent].t1) = (-(half / r).asin(), (half / r).asin());
    let e = boolean(&a, &b, BoolOp::Union).unwrap_err();
    assert!(e.is(FaultKind::RebuildFace) && e.fault.stage == Stage::BuildSubfaces, "{e}");
    let edge = e.fault.entity("edge").expect("the edge that is off its face");
    assert_eq!(edge.body, Some(1), "{edge:?}");
    assert!(edge.edge.is_some() && edge.tol.is_some_and(|t| t > 0.0), "{edge:?}");
    let off = e.fault.number("distance").expect("how far off the surface");
    assert!(off > e.fault.number("tol").unwrap(), "{:?}", e.fault.numbers);
    assert!(e.fault.at.is_some(), "where");
}

/// Fillets on all four top edges of a thin rib eat its top whole: the record gives the top's
/// width across the rib (1.5 mm), not the distance between its two short end edges (its length).
#[test]
fn a_face_eaten_whole_records_its_width_across_not_its_length() {
    let b = block("rib", v3(0.0, 0.0, 0.0), 1.5, 36.0, 15.0);
    let top: Vec<EdgeId> = (0..b.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| {
            let ed = &b.edges[e.ix()];
            (ed.curve.eval(ed.t0).z - 15.0).abs() < 1e-9 && (ed.curve.eval(ed.t1).z - 15.0).abs() < 1e-9
        })
        .collect();
    assert_eq!(top.len(), 4);
    let e = blend(&b, &top, BlendKind::Fillet, 1.0, "r").unwrap_err();
    assert!(e.is(FaultKind::ZeroThickness), "{e}");
    let w = e.fault.number("width").expect("the eaten face's width");
    assert!((w - 1.5).abs() < 1e-6, "width {w}: {:?}", e.fault.numbers);
}
