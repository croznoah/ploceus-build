//! Blends that eat a whole face: a square post's top rounded (or chamfered) by half its
//! width on all four edges, and a rib's top chamfered by half its width. Each builds, valid
//! and watertight, with the volume the shape has in closed form.
#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::*;
use ploceus_geom::Vec3;
use ploceus_kernel::*;

fn top_edges(b: &Body) -> Vec<EdgeId> {
    (0..b.edges.len() as u32).map(EdgeId).filter(|&e| b.edge_faces(e).iter().any(|f| b.faces[f.ix()].tag.role == "top")).collect()
}

fn sound(r: &Body) -> f64 {
    assert!(check(r).is_valid(), "{:?}", check(r).problems);
    assert!(tessellate(r, &MeshParams::default()).is_watertight());
    mass_props(r).volume
}

#[test]
fn square_post_rounded_on_all_top_edges() {
    // 4 x 4 x 10, r 2: the four rounds meet in a cloister vault, its cap above the rounds'
    // axes half a bicylinder (8 r^3 / 3).
    let b = Shape::Block { at: Vec3 { x: 1.0, y: -2.0, z: 0.0 }, w: 4.0, d: 4.0, h: 10.0 }.body("post").unwrap();
    let r = blend(&b, &top_edges(&b), BlendKind::Fillet, 2.0, "r").unwrap();
    let want = 4.0 * 4.0 * 8.0 + 8.0 * 8.0 / 3.0;
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
}

#[test]
fn square_post_chamfered_to_a_point() {
    // 4 x 4 x 10, chamfer 2: a pyramid 2 high on a 4 x 4 x 8 block.
    let b = Shape::Block { at: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, w: 4.0, d: 4.0, h: 10.0 }.body("post").unwrap();
    let r = blend(&b, &top_edges(&b), BlendKind::Chamfer, 2.0, "c").unwrap();
    let want = 4.0 * 4.0 * 8.0 + 16.0 * 2.0 / 3.0;
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
}

#[test]
fn rib_chamfered_to_a_ridge() {
    // A 4 x 20 x 6 block, its two long top edges chamfered 2: a gable, 2 x 2 / 2 off each side.
    let b = Shape::Block { at: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, w: 4.0, d: 20.0, h: 6.0 }.body("rib").unwrap();
    let long: Vec<EdgeId> = top_edges(&b)
        .into_iter()
        .filter(|&e| matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Line { dir, .. } if dir.y.abs() > 0.5))
        .collect();
    assert_eq!(long.len(), 2);
    let r = blend(&b, &long, BlendKind::Chamfer, 2.0, "c").unwrap();
    let want = 4.0 * 20.0 * 6.0 - 2.0 * 2.0 * 20.0;
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
    // All four top edges: a hip roof, the ridge 16 long.
    let r = blend(&b, &top_edges(&b), BlendKind::Chamfer, 2.0, "c").unwrap();
    let want = 4.0 * 20.0 * 4.0 + 4.0 * 16.0 + 2.0 * (4.0 * 2.0 * 2.0 / 3.0);
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
}

#[test]
fn round_after_an_earlier_round_ate_the_ends() {
    // A 30 x 6 bar whose upright edges are rounded 3: its ends are eaten whole (half
    // cylinders). Its top edges, straight and round, then rounded 1.
    let b = Shape::Block { at: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, w: 30.0, d: 6.0, h: 10.0 }.body("bar").unwrap();
    let upright: Vec<EdgeId> = (0..b.edges.len() as u32)
        .map(EdgeId)
        .filter(|&e| matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Line { dir, .. } if dir.z.abs() > 0.5))
        .collect();
    let a = blend(&b, &upright, BlendKind::Fillet, 3.0, "a").unwrap();
    let ends = 30.0 * 6.0 * 10.0 - (36.0 - 9.0 * std::f64::consts::PI) * 10.0;
    assert!((sound(&a) - ends).abs() < 1e-6, "{} vs {ends}", mass_props(&a).volume);
    let r = blend(&a, &top_edges(&a), BlendKind::Fillet, 1.0, "r").unwrap();
    // The round takes (1 - pi/4) r^2 of section along the 48 mm of straight edge, and (by
    // Pappus) once round the half-cylinder ends at the radius of that section's centroid,
    // (10 - 3 pi) / (12 - 3 pi) r in from the side.
    use std::f64::consts::PI;
    let rho = 3.0 - (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI);
    let want = ends - (1.0 - PI / 4.0) * (48.0 + 2.0 * PI * rho);
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
}

#[test]
fn post_rounded_on_every_edge_is_not_a_mitre() {
    // Every edge of a 4 x 4 (or 4 x 8) post at r 2: three rounds meet at each corner, which
    // needs a ball there (the limit of smaller sizes is a capsule or a soap bar). Full rounds
    // mitred into the upright rounds leave creases instead, 4 mm^3 too much: refused, or built
    // as the limit of the sizes just under it.
    for d in [4.0, 8.0] {
        let b = Shape::Block { at: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, w: 4.0, d, h: 20.0 }.body("post").unwrap();
        let all: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).collect();
        let near = blend(&b, &all, BlendKind::Fillet, 1.999, "r").map(|r| sound(&r));
        if let Ok(r) = blend(&b, &all, BlendKind::Fillet, 2.0, "r") {
            let near = near.expect("r 1.999 builds where r 2 does");
            assert!((sound(&r) - near).abs() < 0.05, "d {d}: r 2 gives {}, r 1.999 {near}", mass_props(&r).volume);
        }
    }
}

#[test]
fn cylinder_ends_chamfered_to_a_point() {
    // A chamfer as big as the end's radius eats the disc: a pointed cone, r^2 h / 3 on top.
    use std::f64::consts::PI;
    let b = Shape::Cyl { at: Vec3 { x: 1.0, y: 2.0, z: 0.0 }, r: 3.0, h: 10.0 }.body("pin").unwrap();
    let top = top_edges(&b);
    assert_eq!(top.len(), 1);
    let r = blend(&b, &top, BlendKind::Chamfer, 3.0, "c").unwrap();
    let want = PI * 9.0 * 7.0 + PI * 9.0 * 3.0 / 3.0;
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
    // Both ends.
    let all: Vec<EdgeId> = (0..b.edges.len() as u32).map(EdgeId).filter(|&e| matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Circle { .. })).collect();
    assert_eq!(all.len(), 2);
    let r = blend(&b, &all, BlendKind::Chamfer, 3.0, "c").unwrap();
    let want = PI * 9.0 * 4.0 + 2.0 * PI * 9.0 * 3.0 / 3.0;
    assert!((sound(&r) - want).abs() < 1e-6, "{} vs {want}", mass_props(&r).volume);
    // Past the radius it is still refused.
    assert!(blend(&b, &top, BlendKind::Chamfer, 3.2, "c").is_err());
}
