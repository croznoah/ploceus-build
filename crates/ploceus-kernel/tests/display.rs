//! Display meshing at view-dependent quality: closed meshes at every quality, the chord error
//! within half a pixel, fewer triangles the smaller a part is on screen, and export meshing
//! untouched by any of it.

use ploceus_geom::{Frame, v2};
use ploceus_kernel::display::{self, params_for_pixel};
use ploceus_kernel::profile::circle_loop;
use ploceus_kernel::*;

const PIXELS: [f64; 9] = [0.0005, 0.004, 0.02, 0.05, 0.1, 0.4, 1.5, 6.0, 40.0];

fn plate() -> Body {
    let p = Profile::rounded_rect(40.0, 30.0, 5.0).with_hole(circle_loop(v2(-10.0, 0.0), 1.5, "hole")).with_hole(Profile::slot(12.0, 4.0).outer.reversed());
    extrude(&Frame::WORLD, &p, 6.0, &ExtrudeNames::new("plate")).unwrap()
}

fn post(r: f64, h: f64) -> Body {
    extrude(&Frame::WORLD, &Profile::circle(r, "side"), h, &ExtrudeNames::new("post")).unwrap()
}

#[test]
fn parameters_follow_the_pixel_and_stay_in_bounds() {
    let mut last = params_for_pixel(PIXELS[0]);
    for px in PIXELS {
        let p = params_for_pixel(px);
        assert!(p.chord_tol >= display::FINEST_CHORD && p.chord_tol <= display::COARSEST_CHORD);
        assert!(p.max_angle >= 0.1 && p.max_angle <= 0.5);
        assert!(p.chord_tol >= last.chord_tol && p.max_angle >= last.max_angle, "coarser pixels never mesh finer");
        last = p;
    }
    // Half a pixel, inside the bounds.
    assert!((params_for_pixel(0.1).chord_tol - 0.05).abs() < 1e-12);
    // Nonsense in, a sane default out.
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let p = params_for_pixel(bad);
        assert!(p.chord_tol.is_finite() && p.chord_tol > 0.0);
    }
    assert!((display::pixel_mm(100.0, 1000.0) - 0.1).abs() < 1e-12);
}

#[test]
fn every_quality_is_closed() {
    let bodies = [plate(), post(4.0, 10.0), post(0.3, 2.0), post(80.0, 3.0)];
    for b in &bodies {
        for px in PIXELS {
            let m = display::display_mesh(b, px);
            assert!(m.is_watertight(), "open mesh at {px} mm a pixel: {:?}", m.open_edges().first());
            assert!(!m.triangles.is_empty());
            // A circle never has fewer than 13 segments, so the volume never collapses.
            let v = mass_props(b).volume;
            assert!((m.volume() - v).abs() / v < 0.05, "{px} mm a pixel: mesh volume {} vs {v}", m.volume());
        }
    }
}

#[test]
fn chord_error_is_within_half_a_pixel() {
    let r = 20.0;
    let b = post(r, 10.0);
    for px in [0.01, 0.1, 1.0] {
        let p = params_for_pixel(px);
        let m = tessellate(&b, &p);
        // Every point of every side triangle is within the chord tolerance of the cylinder:
        // the worst is the middle of a chord (all vertices are on the surface).
        let mut worst: f64 = 0.0;
        for t in &m.triangles {
            let [a, bb, c] = t.map(|i| m.positions[i as usize]);
            for q in [(a + bb) * 0.5, (bb + c) * 0.5, (a + c) * 0.5, (a + bb + c) * (1.0 / 3.0)] {
                let rr = (q.x * q.x + q.y * q.y).sqrt();
                // Only points on the side wall (caps are planar and exact).
                if q.z > 1e-6 && q.z < 10.0 - 1e-6 {
                    worst = worst.max(r - rr);
                }
            }
        }
        assert!(worst <= p.chord_tol * 1.0001 + 1e-9, "{px} mm a pixel: chord error {worst} > {}", p.chord_tol);
    }
}

#[test]
fn smaller_on_screen_is_fewer_triangles() {
    let b = plate();
    let counts: Vec<usize> = PIXELS.iter().map(|&px| display::display_mesh(&b, px).triangles.len()).collect();
    for w in counts.windows(2) {
        assert!(w[1] <= w[0], "triangle counts must not grow as pixels grow: {counts:?}");
    }
    assert!(counts[0] > 4 * counts[counts.len() - 1], "{counts:?}");
    // A thumbnail of the whole plate (128 px across its diagonal) is far cheaper than the old
    // fixed display mesh.
    let thumb = tessellate(&b, &display::preview_params(&b, 128.0)).triangles.len();
    let old = tessellate(&b, &MeshParams { chord_tol: 0.02, max_angle: 0.15 }).triangles.len();
    assert!(thumb * 2 < old, "thumbnail {thumb} vs fixed {old}");
}

#[test]
fn export_meshing_is_not_view_dependent() {
    assert_eq!((display::EXPORT.chord_tol, display::EXPORT.max_angle), (0.005, 0.1));
    let b = post(4.0, 10.0);
    let a = tessellate(&b, &display::EXPORT);
    let again = tessellate(&b, &MeshParams { chord_tol: 0.005, max_angle: 0.1 });
    assert_eq!(a.triangles.len(), again.triangles.len());
}
