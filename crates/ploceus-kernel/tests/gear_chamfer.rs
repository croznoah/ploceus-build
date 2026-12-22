//! A gear with its bottom outline chamfered (`gearing::chamfered`): the 45-degree band and the
//! gear above it built whole and joined on their common outline without a boolean. The join
//! is checked against the boolean union of the same two pieces, the band's faces against the
//! chamfer's 45 degrees, and the solid against the validator.

use ploceus_geom::{Frame, v3};
use ploceus_kernel::gearing::{self, ToothForm};
use ploceus_kernel::*;
use ploceus_kernel_testmods::timing;

fn outline(z: usize, m: f64) -> Profile {
    gearing::outline(z, &ToothForm { z: z as f64, m, alpha: 20f64.to_radians(), add: m, ded: 1.25 * m, thin: 0.0 }).unwrap()
}

/// The same gear the slow way: band ∪ the gear above, by boolean.
fn by_boolean(p: &Profile, h: f64, twist: f64, c: f64) -> Body {
    let pn = p.clone().normalized();
    let turn = twist * c / h;
    let fr = Frame::WORLD;
    let rot = |q: ploceus_geom::Vec2| ploceus_geom::v2(turn.cos() * q.x - turn.sin() * q.y, turn.sin() * q.x + turn.cos() * q.y);
    let at_c = Profile { outer: ProfileLoop { segs: pn.outer.segs.iter().map(|s| s.mapped(rot)).collect() }, holes: vec![] };
    let band = extrude_drafted(&fr, &at_c, c, -1.0, c, &ExtrudeNames::new("b")).unwrap();
    let up = Frame { origin: v3(0.0, 0.0, c), x: v3(turn.cos(), turn.sin(), 0.0), y: v3(-turn.sin(), turn.cos(), 0.0), z: fr.z };
    let above = if twist == 0.0 { extrude(&up, &pn, h - c, &ExtrudeNames::new("g")).unwrap() } else { gearing::helical(&up, &pn, h - c, twist * (h - c) / h, "g").unwrap() };
    boolean(&band, &above, BoolOp::Union).unwrap()
}

fn chamfer_faces_lean_45(b: &Body) {
    for (i, f) in b.faces.iter().enumerate() {
        if f.tag.role != "chamfer" {
            continue;
        }
        let fid = FaceId(i as u32);
        // Planes and cones: the lean is the same everywhere, so at an edge's middle.
        let c = b.loops[f.loops[0].ix()].coedges[0];
        let e = &b.edges[b.coedges[c.ix()].edge.ix()];
        let uv = b.surface_of(fid).project(e.curve.eval(0.5 * (e.t0 + e.t1)));
        let n = b.face_normal(fid, uv.x, uv.y);
        assert!((n.z + std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9, "chamfer face {i} faces {n:?}, not 45 degrees down");
    }
}

#[test]
fn a_spur_gear_chamfered_is_the_union_of_its_band_and_body() {
    for &(z, m, h, c) in &[(20usize, 2.0, 8.0, 0.4), (12, 1.5, 5.0, 0.3), (40, 1.0, 6.0, 0.25)] {
        let p = outline(z, m);
        let slow = timing::starved();
        let t = std::time::Instant::now();
        let g = gearing::chamfered(&Frame::WORLD, &p, h, 0.0, c, "g").unwrap();
        let built = t.elapsed();
        let v = validate(&g);
        assert!(v.problems.is_empty(), "{z} teeth: {:?}", v.problems);
        let want = mass_props(&by_boolean(&p, h, 0.0, c)).volume;
        let got = mass_props(&g).volume;
        assert!((got - want).abs() < 1e-7 * want, "{z} teeth: {got} against {want}");
        // Less than the plain prism by about the outline's length times c²/2.
        let plain = mass_props(&extrude(&Frame::WORLD, &p, h, &ExtrudeNames::new("p")).unwrap()).volume;
        let len: f64 = p.outer.segs.iter().map(|s| s.length()).sum();
        let cut = plain - got;
        assert!(cut > 0.0 && (cut - len * c * c / 2.0).abs() < 0.15 * len * c * c / 2.0, "{z} teeth: cut {cut}, outline {len}");
        chamfer_faces_lean_45(&g);
        assert!(built.as_secs_f64() < timing::scale(1.0, slow), "{z} teeth took {built:?}");
    }
}

#[test]
fn a_helical_gear_chamfered_is_the_union_of_its_band_and_body() {
    for &(z, m, h, helix, c) in &[(20usize, 2.0, 8.0, 15.0f64, 0.4), (30, 2.0, 8.0, -15.0, 0.4), (16, 1.0, 6.0, 30.0, 0.3)] {
        let p = outline(z, m);
        let rp = m * z as f64 / 2.0;
        let twist = h * helix.to_radians().tan() / rp;
        let g = gearing::chamfered(&Frame::WORLD, &p, h, twist, c, "g").unwrap();
        let v = validate(&g);
        assert!(v.problems.is_empty(), "{z} teeth: {:?}", v.problems);
        let want = mass_props(&by_boolean(&p, h, twist, c)).volume;
        let got = mass_props(&g).volume;
        assert!((got - want).abs() < 1e-6 * want, "{z} teeth helix {helix}: {got} against {want}");
        chamfer_faces_lean_45(&g);
    }
}

#[test]
fn a_chamfer_wider_than_the_tip_land_is_refused() {
    let p = outline(20, 2.0);
    let e = gearing::chamfered(&Frame::WORLD, &p, 8.0, 0.0, 1.5, "g").unwrap_err();
    assert!(e.message.contains("chamfer"), "{}", e.message);
    assert!(gearing::chamfered(&Frame::WORLD, &p, 8.0, 0.0, 9.0, "g").is_err());
}
