//! Ploceus's FEA against an independent reference solver on five parts (TODO 10.3).
//!
//! The references come from `tools/fea_reference/reference.py`: a separate T10 solver written
//! in Python + numpy on its own structured meshes (no reference FEA package is installed on the
//! development machine). For each part it wrote the part's exact surface, its supports and
//! load, and the value at each probe with how much it changed from the coarser reference mesh
//! (`tests/reference/fea/<part>.surf`). Here ploceus meshes that surface with its own mesher,
//! solves, and every probe must agree within a tolerance: 3% for displacements and 6% for
//! stresses, plus twice the reference's own change between its two meshes (how far the
//! reference itself may be from converged). The results table is in tools/fea_reference/RESULTS.md.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::P3;
use std::time::Duration;

struct Case {
    name: String,
    vertices: Vec<P3>,
    triangles: Vec<[u32; 3]>,
    tags: Vec<u8>,
    e: f64,
    nu: f64,
    load: (String, u8, Vec<f64>),
    fixed: u8,
    probes: Vec<(String, String, P3, f64, f64)>,
}

fn read(name: &str) -> Case {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference/fea").join(format!("{name}.surf"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut c = Case { name: name.into(), vertices: vec![], triangles: vec![], tags: vec![], e: 0.0, nu: 0.0, load: (String::new(), 0, vec![]), fixed: 1, probes: vec![] };
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        let f = |i: usize| w[i].parse::<f64>().unwrap();
        match w.first().copied() {
            Some("v") => c.vertices.push([f(1), f(2), f(3)]),
            Some("f") => {
                c.triangles.push([w[1].parse().unwrap(), w[2].parse().unwrap(), w[3].parse().unwrap()]);
                c.tags.push(w[4].parse().unwrap());
            }
            Some("material") => (c.e, c.nu) = (f(1), f(2)),
            Some("load") => c.load = (w[1].into(), w[2].parse().unwrap(), (3..w.len()).map(f).collect()),
            Some("support") => c.fixed = w[2].parse().unwrap(),
            Some("probe") => c.probes.push((w[1].into(), w[2].into(), [f(3), f(4), f(5)], f(6), f(7))),
            _ => {}
        }
    }
    c
}

fn tagged(c: &Case, tag: u8) -> Vec<u32> {
    (0..c.triangles.len()).filter(|&i| c.tags[i] == tag).map(|i| i as u32).collect()
}

/// Solve a case with ploceus and compare every probe; returns (probe, ploceus, reference, error %, tolerance %).
fn compare(name: &str) -> Vec<(String, f64, f64, f64, f64)> {
    let c = read(name);
    let load = match c.load.0.as_str() {
        "force" => Load::force("load", tagged(&c, c.load.1), [c.load.2[0], c.load.2[1], c.load.2[2]]),
        _ => Load::pressure("pressure", tagged(&c, c.load.1), c.load.2[0]),
    };
    let problem = FeaProblem {
        vertices: c.vertices.clone(),
        triangles: c.triangles.clone(),
        material: Elastic::isotropic(c.e, c.nu, 1240.0),
        supports: vec![Support::fixed("fixed", tagged(&c, c.fixed))],
        loads: vec![load],
        options: FeaOptions { budget: Duration::from_secs(60), initial_tets: 12000, max_refinements: 3, ..FeaOptions::default() },
    };
    let r = solve(&problem).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    eprintln!("{name}: {} tets, {} dofs, {} refinements, {:?}", r.stats.tets, r.stats.dofs, r.stats.refinements, r.stats.total_time);
    let mut out = Vec::new();
    for (pn, kind, p, reference, change) in &c.probes {
        // A probe on the surface: nudge it a hair inside if the point locator misses it.
        let at = |f: &dyn Fn(P3) -> Option<f64>| -> f64 {
            if let Some(v) = f(*p) {
                return v;
            }
            let cen = c.vertices.iter().fold([0.0; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]).map(|x| x / c.vertices.len() as f64);
            for k in 1..20 {
                let t = 1e-4 * k as f64;
                let q = [p[0] + (cen[0] - p[0]) * t, p[1] + (cen[1] - p[1]) * t, p[2] + (cen[2] - p[2]) * t];
                if let Some(v) = f(q) {
                    return v;
                }
            }
            panic!("{name}: probe {pn} at {p:?} not in the mesh")
        };
        let value = match kind.as_str() {
            "ux" | "uy" | "uz" => {
                let k = ["ux", "uy", "uz"].iter().position(|x| x == kind).unwrap();
                at(&|q| r.displacement_at(q).map(|u| u[k]))
            }
            _ => at(&|q| r.stress_at(q).map(|s| von_mises(&s))),
        };
        let base = if kind == "vm" { 6.0 } else { 3.0 };
        let tol = base + 2.0 * change;
        let err = (value - reference) / reference.abs() * 100.0;
        eprintln!("  {pn:18} {kind}  ploceus {value:12.6}  reference {reference:12.6}  {err:+6.2}%  (tolerance {tol:.1}%)");
        out.push((pn.clone(), value, *reference, err, tol));
    }
    let _ = c.name;
    out
}

fn assert_case(name: &str) {
    let rows = compare(name);
    let bad: Vec<_> = rows.iter().filter(|r| r.3.abs() > r.4).collect();
    assert!(bad.is_empty(), "{name}: probes outside tolerance: {bad:#?}");
}

#[test]
fn cantilever_bracket_matches_the_reference() {
    assert_case("bracket");
}

#[test]
fn l_bracket_matches_the_reference() {
    assert_case("l_bracket");
}

#[test]
fn plate_with_a_hole_matches_the_reference() {
    assert_case("plate_hole");
}

#[test]
fn tube_under_pressure_matches_the_reference() {
    assert_case("tube");
}

#[test]
fn hook_matches_the_reference() {
    assert_case("hook");
}
