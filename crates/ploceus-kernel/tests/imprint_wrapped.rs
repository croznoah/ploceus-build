//! `deform::imprint_wrapped`: a shape wrapped onto a cylinder or ball joined to it directly
//! (a hole in the face round it, its sides closing the gap) must give the same solid as the
//! general boolean, valid, and refuse (None) wherever that is not certain.

use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::deform::{FIT_TOL, Wrap, deform, imprint_wrapped};
use ploceus_kernel::*;

fn cyl(r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD, &Profile::circle(r, "side"), h, &ExtrudeNames::new("body")).unwrap()
}

/// A `w` x `d` plate drawn flat at angle `a` round the z axis on a cylinder of radius `r`,
/// at height `z`, from `z0` out of the face for `len`, wrapped onto it.
fn wrapped_plate(r: f64, a: f64, z: f64, w: f64, d: f64, z0: f64, len: f64) -> Body {
    let radial = v3(a.cos(), a.sin(), 0.0);
    let place = Frame { origin: radial * r + Vec3::Z * z, x: v3(-a.sin(), a.cos(), 0.0), y: Vec3::Z, z: radial };
    let flat = extrude(&place.offset(v3(0.0, 0.0, z0)), &Profile::rect(w, d), len, &ExtrudeNames::new("mark")).unwrap();
    let wr = Wrap::Cylinder { frame: place, axis: Frame::WORLD, radius: r };
    deform(&flat, &wr, FIT_TOL).unwrap().0
}

#[test]
fn a_wrapped_cut_and_boss_join_directly_and_match_the_boolean() {
    let (r, h) = (20.0, 40.0);
    let body = cyl(r, h);
    let v0 = mass_props(&body).volume;
    // Engraved 1 deep, 12 round x 6 high, on the side away from the cylinder's seam: an
    // annular sector between radii 19 and 20, angle 12 / 20.
    let tool = wrapped_plate(r, 2.5, 20.0, 12.0, 6.0, -1.0, 1.0);
    let cut = imprint_wrapped(&body, &tool, true).expect("joins directly");
    assert!(validate(&cut).is_valid(), "{:?}", validate(&cut).problems);
    let sector = 0.5 * (12.0 / r) * (r * r - 19.0 * 19.0) * 6.0;
    let v = mass_props(&cut).volume;
    assert!((v0 - v - sector).abs() < 1e-6 * sector, "{} {sector}", v0 - v);
    // The general boolean of a cutter lifted clear of the face removes the same.
    let lifted = wrapped_plate(r, 2.5, 20.0, 12.0, 6.0, -1.0, 1.5);
    let general = boolean(&body, &lifted, BoolOp::Subtract).unwrap();
    assert!((mass_props(&general).volume - v).abs() < 1e-6 * sector);
    // Raised 1 out: radii 20 to 21.
    let boss = wrapped_plate(r, 2.5, 20.0, 12.0, 6.0, 0.0, 1.0);
    let added = imprint_wrapped(&body, &boss, false).expect("joins directly");
    assert!(validate(&added).is_valid(), "{:?}", validate(&added).problems);
    let sector = 0.5 * (12.0 / r) * (21.0 * 21.0 - r * r) * 6.0;
    assert!((mass_props(&added).volume - v0 - sector).abs() < 1e-6 * sector);
}

#[test]
fn a_shape_across_the_cylinders_seam_joins_once_the_seam_is_turned_away() {
    // The extruded circle's seam runs up the side at angle 0: a shape there crosses it.
    let (r, h) = (20.0, 40.0);
    let body = cyl(r, h);
    let v0 = mass_props(&body).volume;
    let tool = wrapped_plate(r, 0.0, 20.0, 12.0, 6.0, -1.0, 1.0);
    let cut = imprint_wrapped(&body, &tool, true).expect("joins directly");
    assert!(validate(&cut).is_valid(), "{:?}", validate(&cut).problems);
    let sector = 0.5 * (12.0 / r) * (r * r - 19.0 * 19.0) * 6.0;
    assert!((v0 - mass_props(&cut).volume - sector).abs() < 1e-6 * sector);
    // Still exported as a closed mesh.
    let m = ploceus_kernel::validate::validate_mesh(&tessellate(&cut, &MeshParams { chord_tol: 0.005, max_angle: 0.1 }), Some(&cut));
    assert!(m.is_valid(), "{:?}", m.problems);
}

#[test]
fn it_refuses_where_it_cannot_be_sure() {
    let body = cyl(20.0, 40.0);
    // Over the top rim: off the face.
    assert!(imprint_wrapped(&body, &wrapped_plate(20.0, 2.5, 38.0, 12.0, 6.0, -1.0, 1.0), true).is_none());
    // Across something else of the body: a bore 19.5 round inside reaches into a 1 deep cut.
    let bored = boolean(&body, &extrude(&Frame::WORLD.offset(v3(0.0, 0.0, 5.0)), &Profile::circle(19.5, "bore"), 40.0, &ExtrudeNames::new("bore")).unwrap(), BoolOp::Subtract).unwrap();
    assert!(imprint_wrapped(&bored, &wrapped_plate(20.0, 2.5, 20.0, 12.0, 6.0, -1.0, 1.0), true).is_none());
    // A bore well inside it is no obstacle.
    let bored = boolean(&body, &extrude(&Frame::WORLD.offset(v3(0.0, 0.0, 5.0)), &Profile::circle(15.0, "bore"), 40.0, &ExtrudeNames::new("bore")).unwrap(), BoolOp::Subtract).unwrap();
    let cut = imprint_wrapped(&bored, &wrapped_plate(20.0, 2.5, 20.0, 12.0, 6.0, -1.0, 1.0), true).expect("joins directly");
    assert!(validate(&cut).is_valid());
}
