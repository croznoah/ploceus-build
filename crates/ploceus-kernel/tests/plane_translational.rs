//! A plane across a spline surface that is one cross-section carried along a straight line
//! (a G2 fillet along a straight edge between flat faces): the intersection is the section
//! mapped onto the plane, exact on the section's own knots and weights.

use ploceus_geom::nurbs::clamped_knots;
use ploceus_geom::{Curve, Frame, SplineSurface, Surface, Vec3, v3};
use ploceus_kernel::intersect::{Ssi, plane_translational, surfaces};
use std::sync::Arc;

/// A rational quartic section (weights not all 1) carried along `d` over [0, len], with a
/// quintic basis along it (as the blends have).
fn carried(d: Vec3, len: f64) -> SplineSurface {
    let sec = [v3(0.0, 0.0, 3.0), v3(0.0, 0.0, 1.5), v3(0.0, 0.4, 0.3), v3(0.0, 1.5, 0.0), v3(0.0, 3.0, 0.0)];
    let w = [1.0, 0.9, 1.2, 0.9, 1.0];
    let (nu, nv) = (6, 5);
    let mut ctrl = Vec::new();
    let mut ws = Vec::new();
    for i in 0..nu {
        let shift = d * (len * i as f64 / (nu - 1) as f64);
        for j in 0..nv {
            ctrl.push(sec[j] + shift);
            ws.push(w[j]);
        }
    }
    SplineSurface::new(5, 4, clamped_knots(5, 0.0, 1.0, &[]), clamped_knots(4, 0.0, 1.0, &[]), nu, nv, ctrl, ws, false, false, 0.0)
}

#[test]
fn a_slanted_plane_cuts_a_carried_section_exactly() {
    let sp = carried(v3(1.0, 0.0, 0.0), 20.0);
    // The plane halving a corner at x = 10: normal (1, 1, 0).
    let n = v3(1.0, 1.0, 0.0).normalized();
    let x = n.any_perpendicular().normalized();
    let pf = Frame { origin: v3(10.0, 0.0, 0.0), x, y: n.cross(x), z: n };
    let Some(Curve::Spline(c)) = plane_translational(&pf, &sp) else { panic!("no curve") };
    let (t0, t1) = c.domain();
    for k in 0..=50 {
        let p = c.eval(t0 + (t1 - t0) * k as f64 / 50.0);
        // On the plane, and on the surface.
        assert!((p - pf.origin).dot(n).abs() < 1e-12, "{p:?} off the plane");
        let uv = sp.project(p);
        assert!(sp.eval(uv.x, uv.y).distance(p) < 1e-10, "{p:?} off the surface");
    }
    // Through the boolean's entry point too.
    let r = surfaces(&Surface::Plane { frame: pf }, &Surface::Spline(Arc::new(sp.clone())));
    assert!(matches!(r, Ssi::Curves(ref cs) if cs.len() == 1), "{r:?}");
}

#[test]
fn not_for_planes_along_it_or_past_its_end() {
    let sp = carried(v3(1.0, 0.0, 0.0), 20.0);
    // A plane containing the carrying direction: left to the march.
    let pf = Frame { origin: v3(0.0, 1.0, 0.0), x: v3(1.0, 0.0, 0.0), y: v3(0.0, 0.0, 1.0), z: v3(0.0, -1.0, 0.0) };
    assert!(plane_translational(&pf, &sp).is_none());
    // A slanted plane that leaves the surface part way along the section.
    let n = v3(1.0, 1.0, 0.0).normalized();
    let x = n.any_perpendicular().normalized();
    let pf = Frame { origin: v3(21.0, 0.0, 0.0), x, y: n.cross(x), z: n };
    assert!(plane_translational(&pf, &sp).is_none());
    // A surface whose rows are not one section moved along: none.
    let mut bent = sp.clone();
    bent.ctrl[7] = bent.ctrl[7] + v3(0.0, 0.1, 0.0);
    let bent = SplineSurface::new(bent.du, bent.dv, bent.ku.clone(), bent.kv.clone(), bent.nu, bent.nv, bent.ctrl.clone(), bent.weights.clone(), false, false, 0.0);
    let pf = Frame { origin: v3(10.0, 0.0, 0.0), x, y: n.cross(x), z: n };
    assert!(plane_translational(&pf, &bent).is_none());
}
