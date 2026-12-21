//! Spline (NURBS) faces and edges against the analytic ones they stand for: every analytic
//! body converted to its exact NURBS form keeps its volume, validity and booleans.

use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::*;
use std::f64::consts::{PI, TAU};

fn valid(b: &Body) {
    let r = check(b);
    assert!(r.is_valid(), "invalid body:\n  {}", r.problems.join("\n  "));
    let m = tessellate(b, &MeshParams { chord_tol: 0.01, max_angle: 0.1 });
    assert!(m.is_watertight(), "mesh not watertight");
    let (mv, ev) = (m.volume(), mass_props(b).volume);
    assert!((mv - ev).abs() < 0.01 * ev, "mesh volume {mv} vs exact {ev}");
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1.0)
}

fn torus(name: &str, at: Vec3, major: f64, minor: f64) -> Body {
    let c = Profile { outer: circle_loop(v2(major, 0.0), minor, "tube"), holes: vec![] };
    revolve(&Frame::WORLD.offset(at), &c, TAU, &RevolveNames::new(name)).unwrap()
}
fn sphere(name: &str, at: Vec3, r: f64) -> Body {
    let segs = vec![
        Seg::Arc { c: v2(0.0, 0.0), r, a0: -PI / 2.0, sweep: PI, role: "ball".into() },
        Seg::Line { a: v2(0.0, r), b: v2(0.0, -r), role: "axis".into() },
    ];
    revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).unwrap()
}
fn frustum(name: &str, at: Vec3, r0: f64, r1: f64, h: f64) -> Body {
    let pts = [(0.0, 0.0), (r0, 0.0), (r1, h), (0.0, h)];
    let segs = (0..4)
        .map(|i| Seg::Line { a: v2(pts[i].0, pts[i].1), b: v2(pts[(i + 1) % 4].0, pts[(i + 1) % 4].1), role: format!("s{i}") })
        .collect();
    revolve(&Frame::WORLD.offset(at), &Profile { outer: ProfileLoop { segs }, holes: vec![] }, TAU, &RevolveNames::new(name)).unwrap()
}
fn cyl(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}
fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}

/// Each analytic solid and its NURBS form: same volume, area and centroid, closed forms.
#[test]
fn nurbs_forms_keep_mass_properties() {
    let cases: Vec<(&str, Body, f64)> = vec![
        ("block", block("b", v3(1.0, 2.0, 3.0), 10.0, 6.0, 4.0), 240.0),
        ("cylinder", cyl("c", v3(0.0, 0.0, -2.0), 5.0, 7.0), PI * 25.0 * 7.0),
        ("frustum", frustum("f", v3(0.0, 1.0, 0.0), 5.0, 2.0, 6.0), PI * 6.0 / 3.0 * (25.0 + 10.0 + 4.0)),
        ("sphere", sphere("s", v3(1.0, -1.0, 2.0), 4.0), 4.0 / 3.0 * PI * 64.0),
        ("torus", torus("t", v3(0.0, 0.0, 1.0), 10.0, 3.0), 2.0 * PI * PI * 10.0 * 9.0),
    ];
    for (name, b, exact) in cases {
        let mp = mass_props(&b);
        assert!(rel(mp.volume, exact) < 1e-9, "{name}: analytic {} vs {exact}", mp.volume);
        for curves in [false, true] {
            let t = std::time::Instant::now();
            let s = as_splines(&b, curves);
            assert!(s.surfaces.iter().all(|x| matches!(x, ploceus_geom::Surface::Spline(_))));
            valid(&s);
            let ms = mass_props(&s);
            eprintln!("{name} (curves {curves}): volume {:.10} vs {exact:.10} (rel {:.1e}), area {:.6} vs {:.6}, {:?}", ms.volume, rel(ms.volume, exact), ms.area, mp.area, t.elapsed());
            assert!(rel(ms.volume, exact) < 1e-9, "{name}: spline volume {} vs {exact}", ms.volume);
            assert!(rel(ms.area, mp.area) < 1e-9, "{name}: spline area {} vs {}", ms.area, mp.area);
            assert!(ms.centroid.distance(mp.centroid) < 1e-8, "{name}: centroid {:?} vs {:?}", ms.centroid, mp.centroid);
        }
    }
}

/// Booleans with NURBS faces on one side or both give the analytic results.
#[test]
fn nurbs_booleans_match_analytic() {
    let pairs: Vec<(&str, Body, Body)> = vec![
        ("cylinder x block", cyl("c", v3(0.0, 0.0, 0.0), 5.0, 10.0), block("b", v3(3.0, 0.0, 2.0), 8.0, 4.0, 5.0)),
        ("sphere x block", sphere("s", v3(0.0, 0.0, 0.0), 6.0), block("b", v3(4.0, 1.0, -2.0), 6.0, 6.0, 5.0)),
        ("torus x cylinder", torus("t", v3(0.0, 0.0, 0.0), 10.0, 3.0), cyl("c", v3(9.0, 2.0, -5.0), 2.5, 10.0)),
        ("frustum x sphere", frustum("f", v3(0.0, 0.0, 0.0), 6.0, 3.0, 8.0), sphere("s", v3(3.0, 1.0, 6.0), 4.0)),
        ("torus x torus", torus("a", v3(0.0, 0.0, 0.0), 10.0, 3.0), torus("b", v3(7.0, 0.0, 1.0), 8.0, 2.5)),
    ];
    for (name, a, b) in pairs {
        let want: Vec<f64> = [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract].iter().map(|&op| mass_props(&boolean(&a, &b, op).unwrap()).volume).collect();
        for (sa, sb, what) in [(as_splines(&a, true), b.clone(), "spline a"), (as_splines(&a, false), as_splines(&b, true), "both")] {
            let t = std::time::Instant::now();
            for (k, op) in [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract].into_iter().enumerate() {
                let r = boolean(&sa, &sb, op).unwrap_or_else(|e| panic!("{name} ({what}) {op:?}: {e:?}"));
                let v = mass_props(&r).volume;
                eprintln!("{name} ({what}) {op:?}: {v:.9} vs {:.9} (rel {:.1e})", want[k], rel(v, want[k]));
                valid(&r);
                assert!(rel(v, want[k]) < 1e-7, "{name} ({what}) {op:?}: {v} vs {}", want[k]);
            }
            eprintln!("  {:?}", t.elapsed());
        }
    }
}

/// Placed and mirrored spline bodies stay valid with the same volume.
#[test]
fn nurbs_bodies_move_and_mirror() {
    let b = as_splines(&torus("t", v3(1.0, 2.0, 0.0), 8.0, 2.0), true);
    let v = mass_props(&b).volume;
    let p = b.placed(&Frame::new(v3(3.0, -1.0, 2.0), v3(0.2, 0.3, 1.0).normalized(), v3(1.0, 0.0, 0.0)));
    valid(&p);
    assert!(rel(mass_props(&p).volume, v) < 1e-9);
    let m = b.mirrored(&ploceus_geom::frame::Mirror::new(v3(3.0, -2.0, 5.0), v3(0.3, 0.5, 0.8)));
    valid(&m);
    assert!(rel(mass_props(&m).volume, v) < 1e-9, "{} vs {v}", mass_props(&m).volume);
}

/// Offsets of spline faces are fitted (here every face is a NURBS form of a cylinder's);
/// blends on them are built too (rolling ball).
#[test]
fn offsets_and_blends_take_spline_faces() {
    let b = as_splines(&cyl("c", v3(0.0, 0.0, 0.0), 5.0, 10.0), false);
    let top = b.faces.iter().position(|f| f.tag.role == "top").unwrap();
    let o = offset_faces(&b, |f| if f.ix() == top { 1.0 } else { -0.5 }).unwrap();
    valid(&o);
    let want = std::f64::consts::PI * 4.5 * 4.5 * 10.5;
    assert!(rel(mass_props(&o).volume, want) < 1e-6, "{} vs {want}", mass_props(&o).volume);
    let rim: Vec<EdgeId> = (0..b.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| b.edge_faces(e).iter().any(|&f| f.ix() == top) && b.edge_faces(e).iter().any(|&f| b.faces[f.ix()].tag.role == "side"))
        .collect();
    let r = blend(&b, &rim, BlendKind::Fillet, 1.0, "r").unwrap();
    valid(&r);
    assert!(mass_props(&r).volume < mass_props(&b).volume);
}

/// A disc turned from a smooth outline (its seam is a spline line of the surface), with a small
/// block joined on: the search for the nearest point of the disc landed millimetres off on parts
/// of the seam, so joining 1 mm³ took 1352 mm³ away and the mesh had holes.
#[test]
fn joining_a_block_to_a_smooth_turned_disc_adds_what_sticks_out() {
    let p = polygon_smooth(&[(v2(0.0, 0.0), 0.0, false), (v2(1.0, 0.0), 0.0, false), (v2(1.0, 1.0), 0.0, true), (v2(50.0, 1.0), 0.0, true), (v2(1.0, 30.0), 0.0, false), (v2(0.0, 1.0), 0.0, false)]).unwrap();
    let disc = revolve(&Frame::WORLD, &p, std::f64::consts::TAU, &RevolveNames::new("disc")).unwrap();
    let block = extrude(&Frame { origin: v3(0.0, -1.0, 0.0), ..Frame::WORLD }, &Profile::rect(1.0, 1.0), 1.0, &ExtrudeNames::new("block")).unwrap();
    let (a, b) = (mass_props(&disc).volume, mass_props(&block).volume);
    let out = feature_boolean(&disc, &block, BoolOp::Union).unwrap();
    let both = feature_boolean(&disc, &block, BoolOp::Intersect).unwrap();
    let (v, c) = (mass_props(&out).volume, mass_props(&both).volume);
    assert!((v + c - a - b).abs() < 1e-5 * a, "union {v} and overlap {c} of {a} and {b}");
    assert!(v > a && v < a + b, "{v} from {a} and {b}");
    let m = tessellate(&out, &MeshParams { chord_tol: 0.01, max_angle: 0.2 });
    assert!(m.is_watertight());
    // Every point of the surface is its own nearest point.
    for i in 0..disc.faces.len() {
        let ploceus_geom::Surface::Spline(s) = disc.surface_of(FaceId(i as u32)) else { continue };
        let ((ua, ub), (va, vb)) = (s.domain_u(), s.domain_v());
        for j in 0..=40 {
            for k in 0..=400 {
                let q = s.eval(ua + (ub - ua) * j as f64 / 40.0, va + (vb - va) * k as f64 / 400.0);
                let uv = s.project(q);
                assert!(s.eval(uv.x, uv.y).distance(q) < 1e-9, "({j}, {k}): {}", s.eval(uv.x, uv.y).distance(q));
            }
        }
    }
}
