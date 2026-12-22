//! The faster paths agree with the slow ones they replace: projections started from a
//! nearby point (`PCurve::eval_near`) land where a full search does, and mass properties of
//! shelled lofts (fitted offset faces, whose edges are projected curves) stay exact.

use ploceus_geom::{Frame, PCurve, Surface, v3};
use ploceus_kernel::mass::face_area;
use ploceus_kernel::*;
use ploceus_kernel_testmods::timing;
use std::time::Duration;

fn at(z: f64) -> Frame {
    Frame::WORLD.offset(v3(0.0, 0.0, z))
}

/// The benchmark vessel's shape: rounded squares, narrow foot, pinched mouth.
fn vessel() -> Body {
    loft(
        &[(Profile::rounded_rect(49.0, 49.0, 14.0), at(0.0)), (Profile::rounded_rect(80.0, 80.0, 28.0), at(54.0)), (Profile::rounded_rect(52.0, 52.0, 18.0), at(108.0))],
        true,
        &SweepNames::new("body"),
    )
    .unwrap()
}

fn top(b: &Body) -> Vec<FaceId> {
    (0..b.faces.len() as u32).map(FaceId).filter(|&f| b.faces[f.ix()].tag.to_string() == "body.top").collect()
}

#[test]
fn projections_started_nearby_match_a_full_search() {
    let b = vessel();
    let s = shell(&b, 3.0, &top(&b), "inside").unwrap();
    let mut checked = 0;
    for c in &s.coedges {
        let pc = &c.pcurve;
        let PCurve::OnSurface { surf: Surface::Spline(_), track: None, .. } = pc else { continue };
        let e = &s.edges[c.edge.ix()];
        let mut prev = pc.eval(e.t0);
        for k in 1..=40 {
            let t = e.t0 + (e.t1 - e.t0) * k as f64 / 40.0;
            let full = pc.eval(t);
            let near = pc.eval_near(t, prev);
            assert!(full.distance(near) < 1e-9, "t {t}: {full:?} vs {near:?}");
            let (a, da) = pc.eval_deriv(t);
            let (b2, db) = pc.eval_deriv_near(t, prev);
            assert!(a.distance(b2) < 1e-9 && da.distance(db) < 1e-6 * (1.0 + da.length()), "derivative at {t}");
            prev = near;
            checked += 1;
        }
    }
    assert!(checked > 100, "only {checked} projected points on spline faces");
}

#[test]
fn a_shelled_loft_measures_its_wall_against_area_and_a_fine_mesh() {
    // The inside is measured on fitted offset faces with projected edges: the wall's volume
    // must match the wall area times thickness closely, and a fine mesh of the body.
    let b = vessel();
    let s = shell(&b, 3.0, &top(&b), "inside").unwrap();
    let (mo, ms) = (mass_props(&b), mass_props(&s));
    assert!(ms.volume > 0.0 && ms.volume < mo.volume);
    // The wall: about (outer side area + bottom) x 3 mm, a little less on the inside of the curve.
    let outer_area: f64 = (0..b.faces.len() as u32).map(FaceId).filter(|f| b.faces[f.ix()].tag.to_string() != "body.top").map(|f| face_area(&b, f)).sum();
    let ratio = ms.volume / (outer_area * 3.0);
    assert!(ratio > 0.9 && ratio < 1.0, "wall volume {} against area x thickness {}", ms.volume, outer_area * 3.0);
    // Against a fine mesh of the same body (divergence theorem over its triangles).
    let m = tessellate(&s, &MeshParams { chord_tol: 0.002, max_angle: 0.05 });
    let mesh_vol: f64 = m.triangles.iter().map(|t| {
        let (a, b2, c) = (m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]);
        a.dot(b2.cross(c)) / 6.0
    }).sum();
    assert!((mesh_vol - ms.volume).abs() < 2e-3 * ms.volume, "exact {} mesh {mesh_vol}", ms.volume);
}

#[test]
fn a_thread_is_modelled_once_and_copied_with_its_new_name() {
    let (d, p, len) = (7.0, 1.0, 9.0);
    let built = |l: f64| ploceus_kernel::thread_memo::times_built(d, p, (0.0, l), (p / 2.0, l - p / 2.0), 1e-7);
    let t = std::time::Instant::now();
    let before = built(len);
    let a = ploceus_kernel::sweep::thread(&Frame::WORLD, d, p, (0.0, len), (p / 2.0, len - p / 2.0), 1e-7, "bolt").unwrap();
    let first = t.elapsed();
    assert_eq!(built(len), before + 1);
    let t = std::time::Instant::now();
    let b = ploceus_kernel::sweep::thread(&Frame::WORLD, d, p, (0.0, len), (p / 2.0, len - p / 2.0), 1e-7, "screw").unwrap();
    let second = t.elapsed();
    assert_eq!(built(len), before + 1, "the second thread of the same size was modelled again");
    assert!(second * 5 < first, "copy {second:?} against first build {first:?}");
    // The same solid, named for the feature that asked for it.
    assert!(check(&b).is_valid());
    assert_eq!(a.faces.len(), b.faces.len());
    assert!((mass_props(&a).volume - mass_props(&b).volume).abs() < 1e-9);
    assert!(b.faces.iter().all(|f| f.tag.feature == "screw" && f.merged.iter().all(|m| m.feature != "bolt")));
    assert!(a.faces.iter().all(|f| f.tag.feature == "bolt"));
    // Another length is another thread (counted from now: the memo is the whole binary's).
    let longer = built(len + 1.0);
    let _ = ploceus_kernel::sweep::thread(&Frame::WORLD, d, p, (0.0, len + 1.0), (p / 2.0, len + 0.5), 1e-7, "bolt").unwrap();
    assert_eq!(built(len + 1.0), longer + 1);
    assert_eq!(built(len), before + 1);
}

#[test]
fn a_thread_is_modelled_once_per_size_and_placed_anywhere() {
    // A size no other test uses (the memo is shared by the whole test binary).
    let (d, p, len) = (9.0, 1.25, 10.0);
    let (core, ridge) = ((0.0, len), (p / 2.0, len - p / 2.0));
    let threads_built = || ploceus_kernel::thread_memo::times_built(d, p, core, ridge, 1e-7);
    let before = threads_built();
    let here = ploceus_kernel::sweep::thread(&Frame::WORLD, d, p, core, ridge, 1e-7, "stud").unwrap();
    assert_eq!(threads_built(), before + 1);
    let mp = mass_props(&here);
    // Moved along x, y (a grid of studs), and on a tilted, turned face (a side boss).
    let moved = Frame::WORLD.offset(v3(30.0, -12.5, 4.0));
    let tilted = Frame::new(v3(5.0, 7.0, 3.0), v3(1.0, 0.5, 0.3), v3(0.0, 0.0, 1.0));
    for (axis, name) in [(moved, "studs"), (tilted, "side")] {
        // 50 ms on a free core (best of 3, the limit scaled by this thread's share of a busy
        // machine: the tests of the whole crate run beside it).
        let (b, _) = timing::within(Duration::from_millis(50), 3, || ploceus_kernel::sweep::thread(&axis, d, p, core, ridge, 1e-7, name).unwrap()).unwrap_or_else(|e| panic!("placing a copy {e}"));
        assert_eq!(threads_built(), before + 1, "the thread was modelled again at {axis:?}");
        assert!(check(&b).is_valid(), "{:?}", check(&b));
        assert!(b.faces.iter().all(|f| f.tag.feature == name));
        let m = mass_props(&b);
        assert!((m.volume - mp.volume).abs() < 1e-9 * mp.volume, "{} vs {}", m.volume, mp.volume);
        // The centroid moves with the axis: the copy stands where it was asked for.
        let want = axis.to_world(mp.centroid);
        assert!(m.centroid.distance(want) < 1e-7, "centroid {:?} want {want:?}", m.centroid);
    }
    // And it is the thread built there from scratch: same volume and the same faces.
    let fresh = {
        let tilted = Frame::new(v3(5.0, 7.0, 3.0), v3(1.0, 0.5, 0.3), v3(0.0, 0.0, 1.0));
        let other = (d, p, (0.0, len + 0.0001), (p / 2.0, len - p / 2.0));
        let a = ploceus_kernel::sweep::thread(&tilted, other.0, other.1, other.2, other.3, 1e-7, "side").unwrap();
        assert_eq!(ploceus_kernel::thread_memo::times_built(other.0, other.1, other.2, other.3, 1e-7), 1);
        a
    };
    assert!((mass_props(&fresh).volume - mp.volume).abs() < 1e-3 * mp.volume);
    assert_eq!(fresh.faces.len(), here.faces.len());
}

fn cyl(x: f64, y: f64, d: f64, h: f64, name: &str) -> Body {
    extrude(&Frame::WORLD.offset(v3(x, y, -1.0)), &Profile::circle(d / 2.0, "side"), h, &ExtrudeNames::new(name)).unwrap()
}

#[test]
fn a_pattern_is_one_tool_with_its_copies_side_by_side() {
    use ploceus_kernel::compound::combine;
    // A grid of 25 pins, apart: no boolean between them, one shell each.
    let pins: Vec<Body> = (0..25).map(|k| cyl((k % 5) as f64 * 10.0, (k / 5) as f64 * 10.0, 4.0, 5.0, "pins")).collect();
    let one = combine(pins.clone()).unwrap();
    assert!(check(&one).is_valid());
    assert_eq!(one.shells.len(), 25);
    let v_each = mass_props(&pins[0]).volume;
    assert!((mass_props(&one).volume - 25.0 * v_each).abs() < 1e-9 * v_each * 25.0);
    // Joined one at a time, the old way: the same solid.
    let mut seq = pins[0].clone();
    for p in &pins[1..] {
        seq = boolean(&seq, p, BoolOp::Union).unwrap();
    }
    assert_eq!(seq.faces.len(), one.faces.len());
    // Cut from a plate in one boolean: the same as cutting with the sequential union.
    let plate = extrude(&Frame::WORLD.offset(v3(-10.0, -10.0, 0.0)), &Profile::rect(60.0, 60.0), 3.0, &ExtrudeNames::new("plate")).unwrap();
    let plate = plate.placed(&Frame::WORLD.offset(v3(30.0, 30.0, 0.0)));
    let a = boolean(&plate, &one, BoolOp::Subtract).unwrap();
    let b = boolean(&plate, &seq, BoolOp::Subtract).unwrap();
    assert!(check(&a).is_valid());
    assert!((mass_props(&a).volume - mass_props(&b).volume).abs() < 1e-9 * mass_props(&b).volume);
    assert_eq!(a.faces.len(), b.faces.len());
    assert_eq!(topology(&a).through_holes, 25);
}

#[test]
fn overlapping_copies_are_joined_and_apart_ones_kept_apart() {
    use ploceus_kernel::compound::combine;
    // Two clusters of three overlapping discs, far apart.
    let mut tools = Vec::new();
    for (cx, n) in [(0.0, "a"), (100.0, "b")] {
        for k in 0..3 {
            tools.push(cyl(cx + k as f64 * 3.0, 0.0, 6.0, 4.0, n));
        }
    }
    let one = combine(tools.clone()).unwrap();
    assert!(check(&one).is_valid());
    assert_eq!(one.shells.len(), 2);
    let mut seq = tools[0].clone();
    for t in &tools[1..] {
        seq = boolean(&seq, t, BoolOp::Union).unwrap();
    }
    assert!((mass_props(&one).volume - mass_props(&seq).volume).abs() < 1e-9 * mass_props(&seq).volume);
    assert_eq!(topology(&one).solids, 2);
}

#[test]
fn faces_remembered_from_earlier_booleans_and_meshes_change_nothing() {
    // A block that takes one tool after another: most faces go through each boolean untouched
    // and are answered from what was kept of them. Moving a tool cuts other faces, and leaves
    // alone some that were cut before.
    let build = |x: f64| {
        let block = extrude(&Frame::WORLD, &Profile::rounded_rect(60.0, 30.0, 4.0), 8.0, &ExtrudeNames::new("block")).unwrap();
        let mut b = block;
        for k in 0..4 {
            b = boolean(&b, &cyl(-21.0 + 14.0 * k as f64, x, 5.0, 12.0, "holes"), BoolOp::Subtract).unwrap();
        }
        // A bump on the top, a slot through two holes, and one across the whole block (in two
        // parts, its long faces cut apart).
        b = boolean(&b, &cyl(0.0, -x, 6.0, 14.0, "bump"), BoolOp::Union).unwrap();
        b = boolean(&b, &extrude(&Frame::WORLD.offset(v3(-14.0, x, 5.0)), &Profile::rect(16.0, 3.0), 9.0, &ExtrudeNames::new("slot")).unwrap(), BoolOp::Subtract).unwrap();
        b = boolean(&b, &extrude(&Frame::WORLD.offset(v3(14.0, 0.0, -1.0)), &Profile::rect(2.0, 40.0), 20.0, &ExtrudeNames::new("saw")).unwrap(), BoolOp::Subtract).unwrap();
        let meshes = [0.05, 0.01].map(|chord_tol| tessellate(&b, &MeshParams { chord_tol, max_angle: 0.3 }));
        let m = mass_props(&b);
        (format!("{b:?}"), meshes.map(|m| format!("{:?} {:?}", m.positions, m.triangles)), m.volume.to_bits())
    };
    let cold: Vec<_> = [5.0, 6.0].map(|x| pair_cache::cold(|| build(x))).into();
    for _ in 0..2 {
        for (x, want) in [5.0, 6.0].into_iter().zip(&cold) {
            assert!(build(x) == *want, "a build at {x} after others differs from one from nothing");
        }
    }
}

#[test]
fn repeated_cylinders_and_mutated_copies_mesh_identically_to_cold() {
    let a = cyl(0.0, 0.0, 6.125, 12.0, "post");
    for params in [MeshParams::default(), MeshParams { chord_tol: 0.05, max_angle: 0.3 }] {
        let original = tessellate(&a, &params);
        let mut changed = a.clone();
        changed.faces[0].sense = !changed.faces[0].sense;
        for b in [&changed, &cyl(77.4, -54.6, 6.125, 12.0, "other"), &a] {
            let actual = tessellate(b, &params);
            let fresh = pair_cache::cold(|| tessellate(b, &params));
            assert_eq!(actual.positions, fresh.positions);
            assert_eq!(actual.triangles, fresh.triangles);
            assert_eq!(actual.tri_face, fresh.tri_face);
        }
        assert_eq!(original.triangles, tessellate(&a, &params).triangles);
    }
}
