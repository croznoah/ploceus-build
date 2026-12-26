//! Independent checks written by the verifier: closed forms and invariances the
//! implementation's own tests do not cover.

use ploceus_sim::buckling::*;
use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{box_surface, prism_surface, P3};
use std::time::{Duration, Instant};
use ploceus_sim_testmods::timing;

/// The timing test runs alone: every FEA here uses all cores, so a solve timed while the other
/// tests of this binary solve beside it measures them, not the budget.
static TIMED: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

fn opts() -> FeaOptions {
    FeaOptions { budget: Duration::from_secs(30), adaptive: false, ..Default::default() }
}

/// Cantilever under its own weight: delta = w L^4 / (8 E I) + w L^2 / (2 kappa G A).
#[test]
fn cantilever_under_self_weight() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (l, b, h) = (100.0, 10.0, 10.0);
    let (e, nu, rho, gz) = (2000.0, 0.3, 1240.0, 200.0);
    let (v, t) = box_surface([0.0; 3], [l, b, h]);
    let root = tris_where(&v, &t, |q| q[0] == 0.0);
    let p = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, nu, rho),
        supports: vec![Support::fixed("root", root)],
        loads: vec![Load::gravity([0.0, 0.0, -gz])],
        options: opts(),
    };
    let r = solve(&p).unwrap();
    let a = b * h;
    let w = rho * 1e-9 * G0 * gz * a; // N/mm
    let i = b * h.powi(3) / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let delta = w * l.powi(4) / (8.0 * e * i) + w * l * l / (2.0 * 5.0 / 6.0 * g * a);
    let u = r.displacement_at([l, b / 2.0, h / 2.0]).unwrap();
    eprintln!("self weight tip {} vs {delta}", -u[2]);
    assert!(rel(-u[2], delta) < 0.03, "{} vs {delta}", -u[2]);
    // reaction carries the whole weight
    let weight = w * l;
    assert!((r.reactions[0].force[2] - weight).abs() < 1e-6 * weight, "{:?} vs {weight}", r.reactions);
    // root bending stress w L^2 / 2 * (h/2) / I, read a little away from the clamp
    let x = 10.0;
    let m = w * (l - x).powi(2) / 2.0;
    let s = r.stress_at([x, b / 2.0, h]).unwrap();
    assert!(rel(s[0], m * h / 2.0 / i) < 0.04, "{} vs {}", s[0], m * h / 2.0 / i);
}

/// Cantilever along the material axis (printed upright): bending uses E_axis, shear g_axis.
#[test]
fn upright_printed_cantilever_uses_the_axis_modulus() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (l, b) = (100.0, 10.0);
    let (ep, ea, ga, p) = (2000.0, 1200.0, 500.0, 5.0);
    let (v, t) = box_surface([0.0; 3], [b, b, l]);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == l);
    let pr = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::transversely_isotropic(ep, 0.35, ea, 0.3, ga, [0.0, 0.0, 1.0], 1240.0),
        supports: vec![Support::fixed("bed", base)],
        loads: vec![Load::force("top", top, [p, 0.0, 0.0])],
        options: opts(),
    };
    let r = solve(&pr).unwrap();
    let i = b.powi(4) / 12.0;
    let delta = p * l.powi(3) / (3.0 * ea * i) + p * l / (5.0 / 6.0 * ga * b * b);
    let u = r.displacement_at([b / 2.0, b / 2.0, l]).unwrap();
    eprintln!("upright tip {} vs {delta}", u[0]);
    assert!(rel(u[0], delta) < 0.03, "{} vs {delta}", u[0]);
    // the bending tension at the base is across layers and is reported as such
    let lt = r.max_layer_tension.unwrap();
    let sigma = p * l * (b / 2.0) / i;
    assert!(lt.value > 0.8 * sigma, "{lt:?} vs {sigma}");
    assert!(lt.at[2] < 0.2 * l);
}

fn rot(axis: P3, ang: f64, p: P3) -> P3 {
    let n = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let k = [axis[0] / n, axis[1] / n, axis[2] / n];
    let (c, s) = (ang.cos(), ang.sin());
    let kxp = [k[1] * p[2] - k[2] * p[1], k[2] * p[0] - k[0] * p[2], k[0] * p[1] - k[1] * p[0]];
    let kp = k[0] * p[0] + k[1] * p[1] + k[2] * p[2];
    [0, 1, 2].map(|i| p[i] * c + kxp[i] * s + k[i] * kp * (1.0 - c))
}

/// Rotating the part, its loads and its material axis together rotates the answer.
#[test]
fn tilted_material_axis_is_frame_invariant() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (l, b, h) = (60.0, 8.0, 6.0);
    let (ra, ang) = ([0.3, -0.7, 0.5], 0.9);
    let solve_in = |rotate: bool| {
        let r = |p: P3| if rotate { rot(ra, ang, p) } else { p };
        let (v0, t) = box_surface([0.0; 3], [l, b, h]);
        let root = tris_where(&v0, &t, |q| q[0] == 0.0);
        let tip = tris_where(&v0, &t, |q| q[0] == l);
        let v: Vec<P3> = v0.iter().map(|&p| r(p)).collect();
        let pr = FeaProblem {
            vertices: v,
            triangles: t,
            // axis tilted in the beam's own frame so every coupling term is exercised
            material: Elastic::transversely_isotropic(2000.0, 0.35, 1300.0, 0.3, 450.0, r([0.4, 0.3, 1.0]), 1240.0),
            supports: vec![Support::fixed("root", root)],
            loads: vec![Load::force("tip", tip, r([0.0, 1.0, -3.0]))],
            options: FeaOptions { size: Some(2.0), ..opts() },
        };
        let res = solve(&pr).unwrap();
        let u = res.displacement_at(r([l, b / 2.0, h / 2.0])).unwrap();
        // stress across layers at mid-span on the top face (the peak itself sits at the
        // clamp rim, which is mesh dependent)
        let a = r([0.4, 0.3, 1.0]);
        let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        let a = a.map(|x| x / n);
        let s = res.stress_at(r([l / 2.0, b / 2.0, h])).unwrap();
        let sa = [s[0] * a[0] + s[5] * a[1] + s[4] * a[2], s[5] * a[0] + s[1] * a[1] + s[3] * a[2], s[4] * a[0] + s[3] * a[1] + s[2] * a[2]];
        let across = sa[0] * a[0] + sa[1] * a[1] + sa[2] * a[2];
        let vm_mid = res.stress_at(r([l / 2.0, b / 2.0, h])).map(|s| {
            (0.5 * ((s[0] - s[1]).powi(2) + (s[1] - s[2]).powi(2) + (s[2] - s[0]).powi(2)) + 3.0 * (s[3] * s[3] + s[4] * s[4] + s[5] * s[5])).sqrt()
        });
        (u, vm_mid.unwrap(), across)
    };
    let (u0, vm0, lt0) = solve_in(false);
    let (u1, vm1, lt1) = solve_in(true);
    let u0r = rot(ra, ang, u0);
    let du = ((u0r[0] - u1[0]).powi(2) + (u0r[1] - u1[1]).powi(2) + (u0r[2] - u1[2]).powi(2)).sqrt();
    let n0 = (u0[0] * u0[0] + u0[1] * u0[1] + u0[2] * u0[2]).sqrt();
    eprintln!("u0 {u0:?} rotated {u0r:?} vs {u1:?}; vm {vm0} {vm1}; layer {lt0} {lt1}");
    assert!(du / n0 < 0.01, "{du} / {n0}");
    assert!(rel(vm1, vm0) < 0.03, "{vm0} {vm1}");
    assert!(rel(lt1, lt0) < 0.03, "{lt0} {lt1}");
}

/// A point load at the tip does what the same force spread over the tip face does.
#[test]
fn point_load_matches_face_load_far_away() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (l, b) = (80.0, 8.0);
    let (v, t) = box_surface([0.0; 3], [l, b, b]);
    let root = tris_where(&v, &t, |q| q[0] == 0.0);
    let tip = tris_where(&v, &t, |q| q[0] == l);
    let mk = |load: Load| FeaProblem {
        vertices: v.clone(),
        triangles: t.clone(),
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        supports: vec![Support::fixed("root", root.clone())],
        loads: vec![load],
        options: opts(),
    };
    let a = solve(&mk(Load::force("tip", tip.clone(), [0.0, 0.0, -4.0]))).unwrap();
    let p = solve(&mk(Load::point("tip", [l, b / 2.0, b / 2.0], [0.0, 0.0, -4.0]))).unwrap();
    let ua = a.displacement_at([l / 2.0, b / 2.0, b / 2.0]).unwrap()[2];
    let up = p.displacement_at([l / 2.0, b / 2.0, b / 2.0]).unwrap()[2];
    assert!(rel(up, ua) < 0.01, "{up} vs {ua}");
    assert!((p.reactions[0].force[2] - 4.0).abs() < 1e-6);
}

/// Fixed base, top held sideways but free to turn: Pcr = pi^2 E I / (0.699 L)^2.
#[test]
fn fixed_pinned_column_buckling() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (b, l, e, p) = (10.0, 250.0, 2000.0, 10.0);
    let (v, t) = box_surface([0.0; 3], [b, b, l]);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == l);
    // the top face held sideways only: its nodes can still move along z, so it turns (pin)
    let pr = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, 0.3, 0.0),
        supports: vec![Support::fixed("base", base), Support::directions("top guide", top.clone(), vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])],
        loads: vec![Load::force("top", top, [0.0, 0.0, -p])],
        options: FeaOptions { size: Some(3.5), ..opts() },
    };
    let r = buckling(&pr, &BucklingOptions::default()).unwrap();
    let i = b.powi(4) / 12.0;
    let pcr = std::f64::consts::PI.powi(2) * e * i / (0.6992 * l).powi(2);
    eprintln!("fixed-pinned factor {} vs {}", r.factors[0], pcr / p);
    assert!(rel(r.factors[0], pcr / p) < 0.04, "{} vs {}", r.factors[0], pcr / p);
    // the mode peaks between the ends (about 0.6 L for fixed-pinned)
    let z = r.mode_peak.unwrap().at[2];
    assert!(z > 0.45 * l && z < 0.8 * l, "{z}");
}

/// Default options on a many-faceted part keep to the 2 s budget (or refuse, on a busy machine).
#[test]
fn default_budget_is_respected_on_a_detailed_part() {
    let _alone = TIMED.write().unwrap_or_else(|e| e.into_inner());
    // splined shaft: 96-segment toothed outline, extruded
    let n = 96;
    let mut poly = Vec::new();
    for k in 0..n {
        let th = std::f64::consts::TAU * k as f64 / n as f64;
        let r = if k % 12 < 6 { 30.0 } else { 26.0 };
        poly.push([r * th.cos(), r * th.sin()]);
    }
    let (v, t) = prism_surface(&poly, 0.0, 40.0);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == 40.0);
    let pr = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2300.0, 0.35, 1240.0),
        supports: vec![Support::fixed("base", base)],
        loads: vec![Load::force("top", top, [100.0, 0.0, -200.0])],
        options: FeaOptions::default(),
    };
    let slow = timing::starved();
    let t0 = Instant::now();
    let r = solve(&pr);
    let el = t0.elapsed();
    // the clock is checked between steps and every few solver iterations: a run ends near its
    // limit (the budget and 1 s) at the latest; leave room for other tests running at the same
    // time (and scaled by this thread's share of a busy machine)
    assert!(el < timing::limit(Duration::from_millis(3500), slow), "{el:?}");
    let r = match r {
        Ok(r) => r,
        // a loaded machine: refused, never cut short to a different answer
        Err(e) => {
            assert!(matches!(e, FeaError::OutOfTime { .. }) && slow > 1.2, "refused at {slow:.2}x: {e}");
            return;
        }
    };
    eprintln!("{el:?} {:?}", r.stats);
    for s in r.summary() {
        eprintln!("  {s}");
    }
    // the work allowance stops refinement and says so
    if r.budget_exhausted {
        assert!(r.summary().iter().any(|s| s.contains("allowance")), "{:?}", r.summary());
    }
    assert!(r.stats.cg_residual <= 1e-6, "{:?}", r.stats);
    assert!((r.reactions[0].force[0] + 100.0).abs() < 1e-3 && (r.reactions[0].force[2] - 200.0).abs() < 1e-3);
}

/// Points outside the part have no value (not a nearest-element guess).
#[test]
fn queries_outside_the_part_are_none() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (v, t) = box_surface([0.0; 3], [10.0, 10.0, 10.0]);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == 10.0);
    let r = solve(&FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        supports: vec![Support::fixed("base", base)],
        loads: vec![Load::force("top", top, [0.0, 0.0, -1.0])],
        options: opts(),
    })
    .unwrap();
    assert!(r.displacement_at([5.0, 5.0, 12.0]).is_none());
    assert!(r.stress_at([-1.0, 5.0, 5.0]).is_none());
    assert!(r.displacement_at([5.0, 5.0, 10.0]).is_some());
}

/// A cantilever with a sharp shoulder near its lightly loaded tip: the peak is at the clamped
/// root, far from the shoulder. It must not be blamed on the sharp edge (a fillet there would
/// not help); the digest says it is a clamp-rim spike and gives the peak away from it.
#[test]
fn clamp_rim_peak_is_not_blamed_on_a_far_sharp_edge() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let poly = [[0.0, 0.0], [100.0, 0.0], [100.0, 6.0], [95.0, 6.0], [95.0, 10.0], [0.0, 10.0]];
    let (v, t) = prism_surface(&poly, 0.0, 10.0);
    let root = tris_where(&v, &t, |q| q[0] == 0.0);
    let tip = tris_where(&v, &t, |q| q[0] == 100.0);
    let r = solve(&FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        supports: vec![Support::fixed("wall", root)],
        loads: vec![Load::force("tip", tip, [0.0, -10.0, 0.0])],
        // a roomy budget so the outcome does not depend on machine load
        options: FeaOptions { budget: Duration::from_secs(30), max_refinements: 2, ..Default::default() },
    })
    .unwrap();
    let text = r.summary();
    for l in &text {
        eprintln!("  {l}");
    }
    assert!(r.max_von_mises.at[0] < 5.0, "{:?}", r.max_von_mises);
    assert!(!r.singular_peak, "{text:?}");
    assert!(!text.iter().any(|l| l.contains("Round that edge")), "{text:?}");
    let note = text.iter().find(|l| l.contains("rim of fixed support 'wall'")).expect("clamp rim note");
    // the beam-theory root stress is 6 M / (b h^2) = 6 * 1000 / 1000 = 6 MPa; the value away
    // from the rim is near it
    let away: f64 = note.split("the peak away from it: ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(away > 4.0 && away < 7.5, "{away}");
}

/// Adaptive refinement on a tessellated hole must not chase the facet creases: refining far
/// below the facet size made the peak creep up every round (31.6, 32.7, 34.1 MPa against a
/// 3D reference of about 31.8 from uniform meshes down to h = 0.35). It now settles near the
/// reference however many rounds it is allowed.
#[test]
fn adaptive_refinement_does_not_chase_tessellation_facets() {
    let _shared = TIMED.read().unwrap_or_else(|e| e.into_inner());
    let (w, l, r, t, sigma) = (50.0, 100.0, 5.0, 2.0, 10.0);
    let seg = 24;
    let mut poly = vec![[r, 0.0], [w / 2.0, 0.0], [w / 2.0, l / 2.0], [0.0, l / 2.0], [0.0, r]];
    for k in 1..seg {
        let th = std::f64::consts::FRAC_PI_2 * (1.0 - k as f64 / seg as f64);
        poly.push([r * th.cos(), r * th.sin()]);
    }
    let (v, tr) = prism_surface(&poly, 0.0, t / 2.0);
    let p = FeaProblem {
        supports: vec![
            Support::slide("x", tris_where(&v, &tr, |q| q[0] == 0.0)),
            Support::slide("y", tris_where(&v, &tr, |q| q[1] == 0.0)),
            Support::slide("z", tris_where(&v, &tr, |q| q[2] == 0.0)),
        ],
        loads: vec![Load::force("end", tris_where(&v, &tr, |q| q[1] == l / 2.0), [0.0, sigma * (w / 2.0) * (t / 2.0), 0.0])],
        vertices: v,
        triangles: tr,
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        // never "settled": only the facet floor or the round limit can stop it
        options: FeaOptions { initial_tets: 1500, budget: Duration::from_secs(300), max_refinements: 3, peak_tolerance: 0.0, ..Default::default() },
    };
    let res = solve(&p).unwrap();
    for s in res.summary() {
        eprintln!("  {s}");
    }
    let reference = 31.8;
    assert!(rel(res.max_von_mises.value, reference) < 0.025, "{} vs {reference}", res.max_von_mises.value);
    assert!(res.stats.tets < 80_000, "{:?}", res.stats);
}
