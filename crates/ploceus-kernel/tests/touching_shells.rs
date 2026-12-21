//! Solids that would touch only along a line or at a point (zero thickness there) build as
//! separate closed shells that share no edge or vertex, as OCCT and Parasolid general
//! booleans give them: union keeps both, intersection is empty, difference leaves the first
//! whole, and a cut whose cavity touches the outside along a line leaves the pieces touching
//! there. Each result is valid (closed, manifold, oriented), meshes watertight with every mesh
//! edge paired, and has the closed-form volume; `contacts` finds each contact again.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::*;
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::{BoolOp, Body, ExtrudeNames, MeshParams, Profile, boolean, boolean_strict, contacts, extrude, mass_props, tessellate, validate, validate_mesh};
use std::f64::consts::PI;

fn block(lo: Vec3, hi: Vec3, name: &str) -> Body {
    let d = hi - lo;
    extrude(&Frame::WORLD.offset(v3(lo.x + d.x / 2.0, lo.y + d.y / 2.0, lo.z)), &Profile::rect(d.x, d.y), d.z, &ExtrudeNames::new(name)).unwrap()
}

/// A cylinder of radius `r` along `dir` from `from`, `l` long.
fn rod(from: Vec3, dir: Vec3, r: f64, l: f64, name: &str) -> Body {
    extrude(&Frame::from_normal(from, dir), &Profile::circle(r, "side"), l, &ExtrudeNames::new(name)).unwrap()
}

fn vol(b: &Body) -> f64 {
    mass_props(b).volume
}

/// Valid as a B-rep and as a mesh (watertight, every mesh edge paired by index, no pinched
/// vertex, no crossing triangles), with the given volume.
fn sound(b: &Body, want: f64, what: &str) {
    valid(b).unwrap_or_else(|e| panic!("{what}: {e}"));
    let v = validate(b);
    assert!(v.is_valid(), "{what}: {:?}", v.problems);
    let m = tessellate(b, &MeshParams::default());
    let vm = validate_mesh(&m, Some(b));
    assert!(vm.is_valid(), "{what}: mesh {:?}", vm.problems);
    assert!((vol(b) - want).abs() < 1e-6 * want, "{what}: volume {} want {want}", vol(b));
}

#[test]
fn blocks_meeting_along_an_edge() {
    let a = block(v3(0.0, 0.0, 0.0), v3(10.0, 10.0, 10.0), "a");
    let b = block(v3(10.0, 10.0, 0.0), v3(20.0, 20.0, 10.0), "b");
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    sound(&u, 2000.0, "union");
    assert_eq!(u.shells.len(), 2);
    let c = contacts(&u);
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].line && (c[0].at - v3(10.0, 10.0, 5.0)).length() < 1e-6, "{c:?}");
    assert_eq!(boolean(&a, &b, BoolOp::Intersect).unwrap_err().message, "the result is empty");
    let s = boolean(&a, &b, BoolOp::Subtract).unwrap();
    sound(&s, 1000.0, "subtract");
    // The strict form still refuses, for tools that need one connected solid.
    let e = boolean_strict(&a, &b, BoolOp::Union).unwrap_err();
    assert!(e.message.starts_with("the result would have zero thickness along an edge"), "{e}");
}

#[test]
fn blocks_meeting_at_a_corner() {
    let a = block(v3(0.0, 0.0, 0.0), v3(10.0, 10.0, 10.0), "a");
    let b = block(v3(10.0, 10.0, 10.0), v3(15.0, 15.0, 15.0), "b");
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    sound(&u, 1125.0, "union");
    assert_eq!(u.shells.len(), 2);
    let c = contacts(&u);
    assert!(c.len() == 1 && !c[0].line && (c[0].at - v3(10.0, 10.0, 10.0)).length() < 1e-6, "{c:?}");
    assert_eq!(boolean(&a, &b, BoolOp::Intersect).unwrap_err().message, "the result is empty");
}

#[test]
fn three_blocks_round_one_edge() {
    // An L of two blocks sharing a face, and a third touching the L's inner corner along the
    // edge where the other two meet: three faces of solid wedges round one line.
    let l = boolean(&block(v3(0.0, 0.0, 0.0), v3(10.0, 10.0, 10.0), "a"), &block(v3(-10.0, 0.0, 0.0), v3(0.0, 10.0, 10.0), "b"), BoolOp::Union).unwrap();
    let l = boolean(&l, &block(v3(-10.0, -10.0, 0.0), v3(0.0, 0.0, 10.0), "c"), BoolOp::Union).unwrap();
    let d = block(v3(0.0, -10.0, 0.0), v3(10.0, 0.0, 5.0), "d");
    let u = boolean(&l, &d, BoolOp::Union).unwrap();
    sound(&u, 3500.0, "union");
    assert_eq!(u.shells.len(), 1, "d shares faces with the L: one solid");
    // Lifted to touch the L only along the edge x = 0, y = 0 above z = 5: a line contact.
    let e = block(v3(5.0, -10.0, 10.0), v3(10.0, -5.0, 15.0), "e");
    let u2 = boolean(&l, &e, BoolOp::Union).unwrap();
    sound(&u2, 3125.0, "union");
}

#[test]
fn cylinder_resting_on_a_block() {
    // A lying cylinder on the top face: touching along a whole line.
    let a = block(v3(-10.0, -10.0, 0.0), v3(10.0, 10.0, 5.0), "a");
    let b = rod(v3(-5.0, 0.0, 8.0), Vec3::X, 3.0, 10.0, "b");
    let (va, vb) = (2000.0, PI * 9.0 * 10.0);
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    sound(&u, va + vb, "union");
    assert_eq!(u.shells.len(), 2);
    let c = contacts(&u);
    assert!(c.iter().any(|c| c.line && (c.at.z - 5.0).abs() < 1e-6), "{c:?}");
    assert_eq!(boolean(&a, &b, BoolOp::Intersect).unwrap_err().message, "the result is empty");
    sound(&boolean(&a, &b, BoolOp::Subtract).unwrap(), va, "subtract");
}

#[test]
fn hole_tangent_to_two_sides_splits_the_block() {
    // A 15 wide block with a 15 mm hole through it: two pieces touching along two lines.
    let a = block(v3(-7.5, -10.0, 0.0), v3(7.5, 10.0, 10.0), "a");
    let b = rod(v3(0.0, 0.0, -1.0), Vec3::Z, 7.5, 12.0, "hole");
    let s = boolean(&a, &b, BoolOp::Subtract).unwrap();
    sound(&s, 15.0 * 20.0 * 10.0 - PI * 7.5 * 7.5 * 10.0, "subtract");
    assert_eq!(s.shells.len(), 2);
    assert_eq!(contacts(&s).iter().filter(|c| c.line).count(), 2, "{:?}", contacts(&s));
    let i = boolean(&a, &b, BoolOp::Intersect).unwrap();
    sound(&i, PI * 7.5 * 7.5 * 10.0, "intersect");
}

#[test]
fn channel_tangent_to_the_bottom() {
    // A channel whose round floor touches the bottom face along a line: one solid, its
    // wall of zero thickness along that line.
    let a = block(v3(-7.5, -7.5, 0.0), v3(12.5, 2.5, 15.0), "a");
    let b = rod(v3(0.0, -10.0, 5.0), Vec3::Y, 5.0, 20.0, "channel");
    let s = boolean(&a, &b, BoolOp::Subtract).unwrap();
    sound(&s, 20.0 * 10.0 * 15.0 - PI * 25.0 * 10.0, "subtract");
}

/// Fuzz cases once refused as zero thickness (seed 0x7a11): every operation now builds a
/// valid solid obeying the volume identities.
#[test]
fn once_refused_contacts_build() {
    let v = |x, y, z| Vec3 { x, y, z };
    let cases = [
        ("pairs 0x7a11 5", Cyl { at: v(10.0, -10.0, 0.0), r: 2.5, h: 5.0 }, Cyl { at: v(10.0, 2.5, 5.0), r: 10.0, h: 5.0 }),
        ("pairs 0x7a11 69", Block { at: v(10.0, 2.5, 0.0), w: 15.0, d: 15.0, h: 10.0 }, Cyl { at: v(10.0, 0.0, 0.0), r: 7.5, h: 15.0 }),
        ("pairs 0x7a11 31", Rounded { at: v(-5.0, -5.0, -2.5), w: 25.0, d: 25.0, h: 20.0, r: 2.5 }, Lying { at: v(5.0, 2.5, 7.5), r: 5.0, l: 25.0, along_y: false }),
        ("near 0x7a11 150", Block { at: v(-2.5, -2.5, 0.0), w: 20.0, d: 15.0, h: 10.0 }, Cyl { at: v(12.499997, -1.4967390957086222, -2.5), r: 5.0, h: 15.0 }),
        ("pairs 0x7c31 137", Block { at: v(2.5, -2.5, 0.0), w: 20.0, d: 10.0, h: 15.0 }, Lying { at: v(0.0, 0.0, 5.0), r: 5.0, l: 30.0, along_y: true }),
        ("pairs 0x7c31 229", Cyl { at: v(5.0, -2.5, 0.0), r: 10.0, h: 10.0 }, Slot { at: v(0.0, -2.5, 5.0), l: 30.0, w: 5.0, h: 20.0 }),
        ("pairs 0x7c31 703", Lying { at: v(-5.0, 2.5, 5.0), r: 4.0, l: 20.0, along_y: false }, Lying { at: v(-10.0, -10.0, 5.0), r: 4.0, l: 30.0, along_y: true }),
        ("pairs 0x7c31 125", Block { at: v(-5.0, 5.0, -5.0), w: 5.0, d: 25.0, h: 15.0 }, Cyl { at: v(2.5, 5.0, -2.5), r: 5.0, h: 5.0 }),
    ];
    let mut failures = Vec::new();
    for (name, sa, sb) in cases {
        let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
        match check_case(&Case { family: Family::Pairs, seed: 0, index: 0, a, b, twin: None, what: name.into() }) {
            Outcome::Ok => {}
            o => failures.push(format!("{name}: {o:?}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
