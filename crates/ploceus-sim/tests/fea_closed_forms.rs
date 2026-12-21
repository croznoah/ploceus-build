//! Linear static FEA against closed-form solutions (TODO 10.3). Quadratic tets at modest
//! meshes should land within a few percent.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{box_surface, ring_sector_surface, P3};
use std::time::Duration;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn opts() -> FeaOptions {
    FeaOptions { budget: Duration::from_secs(30), ..Default::default() }
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

fn show(r: &FeaResult) {
    eprintln!("  stats {:?}", r.stats);
    for l in r.summary() {
        eprintln!("  {l}");
    }
}

#[test]
fn cantilever_tip_deflection_and_bending_stress() {
    let (l, b, h) = (100.0, 10.0, 10.0);
    let (e, nu, p) = (2000.0, 0.3, 10.0);
    let (v, t) = box_surface([0.0; 3], [l, b, h]);
    let root = tris_where(&v, &t, |q| q[0] == 0.0);
    let tip = tris_where(&v, &t, |q| q[0] == l);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, nu, 0.0),
        supports: vec![Support::fixed("root", root)],
        loads: vec![Load::force("tip", tip, [0.0, 0.0, -p])],
        options: opts(),
    };
    let r = solve(&problem).unwrap();
    show(&r);
    let i = b * h * h * h / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let delta = p * l * l * l / (3.0 * e * i) + p * l / (5.0 / 6.0 * g * b * h);
    let u = r.displacement_at([l, b / 2.0, h / 2.0]).unwrap();
    eprintln!("tip deflection {} vs Timoshenko {}", -u[2], delta);
    assert!(rel(-u[2], delta) < 0.03, "deflection {} vs {}", -u[2], delta);
    // bending stress at mid-span, top fibre (tension), bottom (compression)
    let m = p * l / 2.0;
    let sigma = m * (h / 2.0) / i;
    let top = r.stress_at([l / 2.0, b / 2.0, h]).unwrap();
    let bot = r.stress_at([l / 2.0, b / 2.0, 0.0]).unwrap();
    eprintln!("mid-span stress top {} bottom {} vs {}", top[0], bot[0], sigma);
    assert!(rel(top[0], sigma) < 0.03 && rel(-bot[0], sigma) < 0.03);
    // reaction balances the load
    assert!((r.reactions[0].force[2] - p).abs() < 1e-6 * p, "{:?}", r.reactions);
}

#[test]
fn simply_supported_plate_under_pressure() {
    // quarter of an a x a x t plate, symmetry slides on the cut faces, the outer side faces
    // held vertically only (a simple support), uniform pressure q on top.
    let (a, th) = (100.0, 5.0);
    let (e, nu, q) = (2000.0, 0.3, 0.01);
    let half = a / 2.0;
    let (v, t) = box_surface([0.0; 3], [half, half, th]);
    let sx = tris_where(&v, &t, |p| p[0] == 0.0);
    let sy = tris_where(&v, &t, |p| p[1] == 0.0);
    let cx = tris_where(&v, &t, |p| p[0] == half);
    let cy = tris_where(&v, &t, |p| p[1] == half);
    let top = tris_where(&v, &t, |p| p[2] == th);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, nu, 0.0),
        supports: vec![
            // hard simple support: no sag and no tangential movement along the edge
            Support::directions("edge x", sx, vec![[0.0, 0.0, 1.0], [0.0, 1.0, 0.0]]),
            Support::directions("edge y", sy, vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]),
            Support::slide("symmetry x", cx),
            Support::slide("symmetry y", cy),
        ],
        loads: vec![Load::pressure("top", top, q)],
        options: FeaOptions { size: Some(2.5), ..opts() },
    };
    let r = solve(&problem).unwrap();
    show(&r);
    let d = e * th * th * th / (12.0 * (1.0 - nu * nu));
    // Kirchhoff (Timoshenko & Woinowsky-Krieger) 0.00406 q a^4 / D, plus the Mindlin shear
    // correction for a/t = 20 (about +1.3%)
    let w_kirchhoff = 0.00406 * q * a.powi(4) / d;
    let w = r.displacement_at([half, half, th / 2.0]).unwrap()[2];
    eprintln!("centre deflection {} vs Kirchhoff {}", -w, w_kirchhoff);
    assert!(rel(-w, w_kirchhoff * 1.013) < 0.03, "{} vs {}", -w, w_kirchhoff);
    // centre bending stress: 0.2874 q a^2 / t^2 (beta for nu = 0.3)
    let s = r.stress_at([half, half, 0.0]).unwrap();
    let sigma = 0.2874 * q * a * a / (th * th);
    eprintln!("centre bottom stress {} vs {}", s[0], sigma);
    assert!(rel(s[0], sigma) < 0.04, "{} vs {}", s[0], sigma);
}

#[test]
fn thick_walled_cylinder_lame() {
    // quarter ring in plane strain (z held on both ends), internal pressure p
    let (a, b, p) = (10.0, 20.0, 10.0);
    let (e, nu) = (2000.0, 0.3);
    let (v, t) = ring_sector_surface(a, b, 0.0, std::f64::consts::FRAC_PI_2, 0.0, 2.0, 64);
    let inner = tris_where(&v, &t, |q| ((q[0] * q[0] + q[1] * q[1]).sqrt() - a).abs() < 1e-9);
    let mut ends = tris_where(&v, &t, |q| q[2] == 0.0);
    ends.extend(tris_where(&v, &t, |q| q[2] == 2.0));
    let cut_x = tris_where(&v, &t, |q| q[0].abs() < 1e-9);
    let cut_y = tris_where(&v, &t, |q| q[1].abs() < 1e-9);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, nu, 0.0),
        supports: vec![Support::slide("ends", ends), Support::slide("cut x", cut_x), Support::slide("cut y", cut_y)],
        loads: vec![Load::pressure("bore", inner, p)],
        options: FeaOptions { size: Some(1.5), ..opts() },
    };
    let r = solve(&problem).unwrap();
    show(&r);
    let k = p * a * a / (b * b - a * a);
    let ur = |rr: f64| (1.0 + nu) * k / e * ((1.0 - 2.0 * nu) * rr + b * b / rr);
    let hoop = |rr: f64| k * (1.0 + b * b / (rr * rr));
    let radial = |rr: f64| k * (1.0 - b * b / (rr * rr));
    for &(rr, th) in &[(10.0, 0.6), (15.0, 0.8), (19.9, 0.3)] {
        let pt = [rr * f64::cos(th), rr * f64::sin(th), 1.0];
        let u = r.displacement_at(pt).unwrap();
        let urad = u[0] * th.cos() + u[1] * th.sin();
        let s = r.stress_at(pt).unwrap();
        // hoop = n_t . s . n_t with n_t = (-sin, cos, 0)
        let (c, sn) = (th.cos(), th.sin());
        let s_tt = s[0] * sn * sn + s[1] * c * c - 2.0 * s[5] * sn * c;
        let s_rr = s[0] * c * c + s[1] * sn * sn + 2.0 * s[5] * sn * c;
        eprintln!("r {rr}: u_r {urad} vs {}, hoop {s_tt} vs {}, radial {s_rr} vs {}", ur(rr), hoop(rr), radial(rr));
        assert!(rel(urad, ur(rr)) < 0.02);
        assert!(rel(s_tt, hoop(rr)) < 0.03);
        assert!((s_rr - radial(rr)).abs() < 0.03 * p);
    }
    // peak von Mises at the bore: plane strain s_z = nu (s_r + s_t)
    let (sr, st) = (radial(a), hoop(a));
    let sz = nu * (sr + st);
    let vm = (0.5 * ((sr - st).powi(2) + (st - sz).powi(2) + (sz - sr).powi(2))).sqrt();
    eprintln!("peak vm {} vs {vm}", r.max_von_mises.value);
    assert!(rel(r.max_von_mises.value, vm) < 0.04);
}

/// Quarter of a plate with a central hole (width w along x, length l along y, half the
/// thickness), as a closed surface.
fn holed_plate(w: f64, l: f64, r: f64, half_t: f64, seg: usize) -> (Vec<P3>, Vec<[u32; 3]>) {
    let mut poly = vec![[r, 0.0], [w / 2.0, 0.0], [w / 2.0, l / 2.0], [0.0, l / 2.0], [0.0, r]];
    for k in 1..seg {
        let th = std::f64::consts::FRAC_PI_2 * (1.0 - k as f64 / seg as f64);
        poly.push([r * th.cos(), r * th.sin()]);
    }
    ploceus_sim::tetmesh::prism_surface(&poly, 0.0, half_t)
}

#[test]
fn hole_in_a_plate_stress_concentration() {
    let (w, l, r, t, sigma) = (50.0, 100.0, 5.0, 2.0, 10.0);
    let (v, tr) = holed_plate(w, l, r, t / 2.0, 24);
    let sx = tris_where(&v, &tr, |q| q[0] == 0.0);
    let sy = tris_where(&v, &tr, |q| q[1] == 0.0);
    let sz = tris_where(&v, &tr, |q| q[2] == 0.0);
    let end = tris_where(&v, &tr, |q| q[1] == l / 2.0);
    let make = |adaptive: bool| FeaProblem {
        vertices: v.clone(),
        triangles: tr.clone(),
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        supports: vec![Support::slide("sym x", sx.clone()), Support::slide("sym y", sy.clone()), Support::slide("mid plane", sz.clone())],
        loads: vec![Load::force("end", end.clone(), [0.0, sigma * (w / 2.0) * (t / 2.0), 0.0])],
        options: FeaOptions { initial_tets: 1500, adaptive, budget: Duration::from_secs(60), max_refinements: 5, ..Default::default() },
    };
    // Heywood: Kt (net) = 2 + (1 - d/W)^3
    let d = 2.0 * r;
    let kt_net = 2.0 + (1.0 - d / w).powi(3);
    let peak = kt_net * sigma * w / (w - d);
    let coarse = solve(&make(false)).unwrap();
    let fine = solve(&make(true)).unwrap();
    show(&fine);
    let e_coarse = rel(coarse.max_von_mises.value, peak);
    let e_fine = rel(fine.max_von_mises.value, peak);
    eprintln!("peak: coarse {} ({:.1}%), adaptive {} ({:.1}%), Heywood {peak}", coarse.max_von_mises.value, e_coarse * 100.0, fine.max_von_mises.value, e_fine * 100.0);
    // the surface facets of the hole already make the first mesh fine there; the adaptive
    // run must agree and say it converged
    assert!(e_coarse < 0.05, "{e_coarse}");
    assert!(e_fine < 0.03, "{e_fine}");
    assert!(fine.converged, "{:?}", fine.summary());
    // the peak is on the hole edge across the load
    let at = fine.max_von_mises.at;
    assert!((at[0] - r).abs() < 0.3 && at[1].abs() < 0.5, "{at:?}"); // within one hole facet
    assert!(!fine.singular_peak);
}
