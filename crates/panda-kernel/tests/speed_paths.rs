//! The faster paths agree with the slow ones they replace: projections started from a
//! nearby point (`PCurve::eval_near`) land where a full search does, and mass properties of
//! shelled lofts (fitted offset faces, whose edges are projected curves) stay exact.

use panda_geom::{Frame, PCurve, Surface, v3};
use panda_kernel::mass::face_area;
use panda_kernel::*;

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
