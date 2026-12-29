//! The validator: every defect it is for is found and names the feature whose faces it is
//! about, and valid bodies (random booleans included) and their export meshes pass clean.

use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::validate::{Kind, validate_mesh};
use ploceus_kernel::*;

fn block(name: &str, at: Vec3, w: f64, d: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::rect(w, d), h, &ExtrudeNames::new(name)).unwrap()
}
fn cyl(name: &str, at: Vec3, r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD.offset(at), &Profile::circle(r, "side"), h, &ExtrudeNames::new(name)).unwrap()
}
fn export_mesh(b: &Body) -> Mesh {
    tessellate(b, &MeshParams { chord_tol: 0.005, max_angle: 0.1 })
}
fn features(p: &ploceus_kernel::validate::Problem) -> Vec<&str> {
    p.faces.iter().map(|t| t.feature.as_str()).collect()
}

#[test]
fn primitives_and_their_meshes_are_clean() {
    for b in [block("body", Vec3::ZERO, 20.0, 10.0, 5.0), cyl("post", Vec3::ZERO, 4.0, 9.0)] {
        let v = validate(&b);
        assert!(v.is_clean(), "{:?}", v.problems);
        let m = validate_mesh(&export_mesh(&b), Some(&b));
        assert!(m.is_clean(), "{:?}", m.problems);
    }
}

#[test]
fn overlapping_shells_are_faces_passing_through_each_other() {
    // Two solids put in one body without a boolean: each shell is closed and the checker is
    // happy, but their faces cross.
    let mut b = block("body", Vec3::ZERO, 20.0, 20.0, 10.0);
    let post = cyl("post", v3(10.0, 0.0, 5.0), 3.0, 10.0);
    ploceus_kernel::text::append(&mut b, &post);
    assert!(check(&b).is_valid(), "the checker alone does not see it");
    let v = validate(&b);
    assert!(!v.is_valid());
    let x: Vec<_> = v.of_kind(Kind::SelfIntersection).collect();
    assert!(!x.is_empty(), "{:?}", v.problems);
    let fs = features(x[0]);
    assert!(fs.contains(&"body") && fs.contains(&"post"), "{fs:?}");
    assert!(x[0].message.contains("pass through each other"), "{}", x[0].message);
    // Near where they cross: the post's side meets the block's top and side at x = 7..10.
    let at = x[0].at.unwrap();
    assert!(at.z >= 5.0 - 1e-6 && at.z <= 10.0 + 1e-6 && at.x > 6.0, "{at:?}");
    // The mesh made from it says so too.
    let m = validate_mesh(&export_mesh(&b), Some(&b));
    assert!(m.of_kind(Kind::SelfIntersection).next().is_some(), "{:?}", m.problems);
}

#[test]
fn separate_solids_that_do_not_meet_are_valid() {
    let mut b = block("body", Vec3::ZERO, 20.0, 20.0, 10.0);
    ploceus_kernel::text::append(&mut b, &cyl("post", v3(30.0, 0.0, 0.0), 3.0, 10.0));
    let v = validate(&b);
    assert!(v.is_clean(), "{:?}", v.problems);
}

#[test]
fn a_face_turned_round_is_an_orientation_problem_of_its_feature() {
    let mut b = block("body", Vec3::ZERO, 20.0, 10.0, 5.0);
    let mut lid = block("lid", v3(0.0, 0.0, 5.0), 20.0, 10.0, 2.0);
    let f = lid.faces.iter().position(|f| f.tag.role == "top").unwrap();
    lid.faces[f].sense = !lid.faces[f].sense;
    ploceus_kernel::text::append(&mut b, &lid.placed(&Frame::WORLD.offset(v3(40.0, 0.0, 0.0))));
    let v = validate(&b);
    let o: Vec<_> = v.of_kind(Kind::Orientation).collect();
    assert!(!o.is_empty(), "{:?}", v.problems);
    assert!(o.iter().all(|p| features(p) == ["lid"]), "{:?}", o);
}

#[test]
fn a_missing_face_is_open() {
    let mut b = block("body", Vec3::ZERO, 20.0, 10.0, 5.0);
    // Drop the top face's loop from its face: the edges round it have one face only.
    let f = b.faces.iter().position(|f| f.tag.role == "top").unwrap();
    let l = b.faces[f].loops[0];
    for c in b.loops[l.ix()].coedges.clone() {
        b.coedges[c.ix()].edge = b.coedges[b.loops[l.ix()].coedges[0].ix()].edge;
    }
    let v = validate(&b);
    assert!(!v.is_valid());
    assert!(v.problems.iter().any(|p| matches!(p.kind, Kind::Open | Kind::NonManifold)), "{:?}", v.problems);
    assert!(v.problems.iter().any(|p| features(p).contains(&"body")));
}

#[test]
fn near_coincident_cuts_leave_a_sliver_named_after_them() {
    // Rectangles are centred: the cuts span x 0..10 and 10.0004..20.0004.
    let body = block("body", Vec3::ZERO, 40.0, 20.0, 10.0);
    let a = block("a", v3(5.0, 0.0, -1.0), 10.0, 30.0, 12.0);
    let s = block("b", v3(15.0004, 0.0, -1.0), 10.0, 30.0, 12.0);
    let r = boolean(&body, &a, BoolOp::Subtract).unwrap();
    let r = boolean(&r, &s, BoolOp::Subtract).unwrap();
    let v = validate(&r);
    assert!(v.is_valid(), "a sliver alone leaves the solid valid: {:?}", v.problems);
    let sl: Vec<_> = v.of_kind(Kind::Sliver).collect();
    assert!(!sl.is_empty(), "{:?}", v.problems);
    let w = sl[0].size.unwrap();
    assert!((w - 4e-4).abs() < 1e-5, "{w}");
    assert!(sl.iter().any(|p| features(p).contains(&"b") || features(p).contains(&"a")), "{sl:?}");
    // A gap of a tenth of a millimetre is a thin wall, not a sliver.
    let s = block("b", v3(15.1, 0.0, -1.0), 10.0, 30.0, 12.0);
    let r = boolean(&boolean(&body, &a, BoolOp::Subtract).unwrap(), &s, BoolOp::Subtract).unwrap();
    assert!(validate(&r).is_clean());
}

fn tri_mesh() -> Mesh {
    let b = block("body", Vec3::ZERO, 10.0, 10.0, 10.0);
    tessellate(&b, &MeshParams::default())
}

#[test]
fn mesh_defects_are_each_found() {
    let m = tri_mesh();
    assert!(validate_mesh(&m, None).is_clean());
    // A hole.
    let mut open = m.clone();
    open.triangles.pop();
    open.tri_face.pop();
    let v = validate_mesh(&open, None);
    assert!(v.of_kind(Kind::Open).next().is_some(), "{:?}", v.problems);
    // A triangle turned round.
    let mut flip = m.clone();
    flip.triangles[0].swap(1, 2);
    let v = validate_mesh(&flip, None);
    assert!(v.of_kind(Kind::Orientation).next().is_some(), "{:?}", v.problems);
    // The same triangle twice: an edge with three or more triangles.
    let mut many = m.clone();
    many.triangles.push(m.triangles[0]);
    many.tri_face.push(m.tri_face[0]);
    let mut t = m.triangles[0];
    t.swap(1, 2);
    many.triangles.push(t);
    many.tri_face.push(m.tri_face[0]);
    let v = validate_mesh(&many, None);
    assert!(v.of_kind(Kind::NonManifold).next().is_some(), "{:?}", v.problems);
    // All turned round: inside out.
    let mut inside = m.clone();
    for t in &mut inside.triangles {
        t.swap(1, 2);
    }
    let v = validate_mesh(&inside, None);
    assert!(v.of_kind(Kind::InsideOut).next().is_some(), "{:?}", v.problems);
    // A corner used twice.
    let mut deg = m.clone();
    deg.triangles[0][1] = deg.triangles[0][0];
    let v = validate_mesh(&deg, None);
    assert!(!v.is_valid(), "{:?}", v.problems);
    // Two cubes sharing only a corner vertex: pinched.
    let mut pinch = m.clone();
    let n = pinch.positions.len() as u32;
    let corner = pinch.positions.iter().position(|p| p.distance(v3(5.0, 5.0, 10.0)) < 1e-9).unwrap() as u32;
    let shift = v3(10.0, 10.0, 10.0);
    pinch.positions.extend(m.positions.iter().map(|p| *p + shift));
    // The second cube's (-5, -5, 0) corner sits on the first's (5, 5, 10).
    let theirs = m.positions.iter().position(|p| p.distance(v3(-5.0, -5.0, 0.0)) < 1e-9).unwrap() as u32;
    for t in &m.triangles {
        pinch.triangles.push(t.map(|i| if i == theirs { corner } else { i + n }));
        pinch.tri_face.push(m.tri_face[0]);
    }
    let v = validate_mesh(&pinch, None);
    assert!(v.of_kind(Kind::NonManifold).next().is_some(), "{:?}", v.problems);
}

/// Random unions and cuts of boxes and cylinders: whatever the boolean returns is valid and
/// its export mesh is clean (no false alarms from the validator).
#[test]
fn random_booleans_validate_clean() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut checked = 0;
    for i in 0..60 {
        let mut b = block("base", v3(-15.0, -15.0, 0.0), 30.0, 30.0, 10.0);
        for k in 0..3 {
            let at = v3(rnd() * 24.0 - 12.0, rnd() * 24.0 - 12.0, rnd() * 12.0 - 2.0);
            let name = format!("f{i}_{k}");
            let tool = if rnd() < 0.5 { cyl(&name, at, 1.0 + rnd() * 4.0, 2.0 + rnd() * 8.0) } else { block(&name, at, 2.0 + rnd() * 8.0, 2.0 + rnd() * 8.0, 2.0 + rnd() * 8.0) };
            let op = if rnd() < 0.5 { BoolOp::Union } else { BoolOp::Subtract };
            if let Ok(r) = boolean(&b, &tool, op) {
                b = r;
            }
        }
        let v = validate(&b);
        assert!(v.is_valid(), "case {i}: {:?}", v.problems);
        let m = validate_mesh(&export_mesh(&b), Some(&b));
        assert!(m.is_valid(), "case {i}: {:?}", m.problems);
        checked += 1;
    }
    assert_eq!(checked, 60);
}

#[test]
fn a_post_a_hair_inside_a_round_pocket_passes_through_nothing() {
    // The wall and the post are a gap apart that is narrower than the chord error of the mesh the
    // test runs on: the chords cross, the faces do not. With the post over the wall by as much as
    // the gap was wide, and not joined to it, they do cross.
    let tray = |gap: f64, joined: bool| {
        let b = boolean(&cyl("tray", Vec3::ZERO, 48.0, 2.0), &cyl("pocket", v3(0.0, 0.0, 1.0), 42.0, 5.0), BoolOp::Subtract).unwrap();
        let post = cyl("post", v3(38.0 - gap, 0.0, if joined { 1.0 } else { 1.5 }), 4.0, 2.0);
        if joined {
            return boolean(&b, &post, BoolOp::Union).unwrap();
        }
        let mut b = b;
        ploceus_kernel::text::append(&mut b, &post);
        b
    };
    for gap in [0.05, 0.02, 0.01, 0.005] {
        let v = validate(&tray(gap, true));
        assert!(v.is_clean(), "gap {gap}: {:?}", v.problems);
    }
    for over in [0.05, 0.2, 1.0] {
        let v = validate(&tray(-over, false));
        assert!(v.of_kind(Kind::SelfIntersection).next().is_some(), "over by {over}: {:?}", v.problems);
    }
}

#[test]
fn shells_nested_the_right_way_are_valid_and_a_solid_inside_a_solid_is_not() {
    // A sealed cavity (two shells: outward skin, inward void) is a valid solid.
    let outer = block("body", Vec3::ZERO, 30.0, 30.0, 20.0);
    let void = block("cavity", v3(0.0, 0.0, 5.0), 10.0, 10.0, 10.0);
    let hollow = boolean(&outer, &void, BoolOp::Subtract).unwrap();
    let v = validate(&hollow);
    assert!(v.is_clean(), "{:?}", v.problems);
    // An island floating in that cavity (three shells, depth 0, 1, 2) is valid too.
    let island = block("island", v3(0.0, 0.0, 8.0), 4.0, 4.0, 4.0);
    let with_island = boolean(&hollow, &island, BoolOp::Union).unwrap();
    let v = validate(&with_island);
    assert!(v.is_clean(), "{:?}", v.problems);
    // A solid put inside another without a boolean: no faces cross, but the material is
    // counted twice. It is found and names both features.
    let mut doubled = block("body", Vec3::ZERO, 30.0, 30.0, 20.0);
    ploceus_kernel::text::append(&mut doubled, &block("insert", v3(0.0, 0.0, 5.0), 10.0, 10.0, 10.0));
    assert!(check(&doubled).is_valid(), "the checker alone does not see it");
    let v = validate(&doubled);
    assert!(!v.is_valid(), "{:?}", v.problems);
    let p = v.of_kind(Kind::SelfIntersection).next().expect("nested solid reported");
    assert!(p.message.contains("wholly inside"), "{}", p.message);
    let fs = features(p);
    assert!(fs.contains(&"insert") && fs.contains(&"body"), "{fs:?}");
    // Side by side (not nested) the same two blocks are fine.
    let mut apart = block("body", Vec3::ZERO, 30.0, 30.0, 20.0);
    ploceus_kernel::text::append(&mut apart, &block("insert", v3(40.0, 0.0, 5.0), 10.0, 10.0, 10.0));
    assert!(validate(&apart).is_clean());
}
