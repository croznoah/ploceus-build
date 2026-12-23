//! A typical printed bracket: an L section, fixed on the back of its wall, loaded at the tip
//! of its shelf. Checks the budget, equilibrium, the sharp-corner warning, and prints timing.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{prism_surface, P3};
use std::time::{Duration, Instant};
use ploceus_sim_testmods::timing;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn bracket(options: FeaOptions) -> FeaProblem {
    // L profile in xy (wall along y at x 0..5, shelf along x at y 0..5), extruded 30 in z
    let l = [[0.0, 0.0], [40.0, 0.0], [40.0, 5.0], [5.0, 5.0], [5.0, 40.0], [0.0, 40.0]];
    let (v, t) = prism_surface(&l, 0.0, 30.0);
    let back = tris_where(&v, &t, |p| p[0] == 0.0);
    let tip = tris_where(&v, &t, |p| p[0] == 40.0);
    FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(3500.0, 0.36, 1240.0),
        supports: vec![Support::fixed("wall back", back)],
        loads: vec![Load::force("shelf tip", tip, [0.0, -50.0, 0.0]), Load::gravity([0.0, -1.0, 0.0])],
        options,
    }
}

#[test]
fn bracket_solves_within_budget() {
    // The default budget on a free core; on a busy machine (the whole crate's tests run beside
    // this one) the budget and the limit are scaled by this thread's share of a core.
    let slow = timing::starved();
    let p = bracket(FeaOptions { budget: FeaOptions::default().budget.mul_f64(slow), ..FeaOptions::default() });
    let t = Instant::now();
    let r = solve(&p).unwrap();
    let el = t.elapsed();
    for l in r.summary() {
        eprintln!("  {l}");
    }
    eprintln!("  {:?}", r.stats);
    // budget is honoured up to the last uninterruptible step
    assert!(el < timing::limit(Duration::from_secs(6), slow), "took {el:?}");
    // equilibrium: reactions balance load + weight
    let rsum = r.reactions.iter().fold([0.0; 3], |a, x| [a[0] + x.force[0], a[1] + x.force[1], a[2] + x.force[2]]);
    for k in 0..3 {
        assert!((rsum[k] + r.applied_total[k]).abs() < 1e-6 * 50.0, "{rsum:?} vs {:?}", r.applied_total);
    }
    // weight = rho V g: V = (40*5 + 35*5) * 30
    let w = 1240.0e-9 * 9.80665 * 375.0 * 30.0;
    assert!((r.applied_total[1] + 50.0 + w).abs() < 1e-9 * 50.0, "{:?}", r.applied_total);
    // the peak is at the sharp inside corner (5, 5, z) or the clamped edge
    assert!(r.max_von_mises.value > 0.0);
}

#[test]
fn sharp_inside_corner_is_flagged_as_singular() {
    let p = bracket(FeaOptions { budget: Duration::from_secs(60), max_refinements: 4, initial_tets: 3000, ..Default::default() });
    let r = solve(&p).unwrap();
    for l in r.summary() {
        eprintln!("  {l}");
    }
    let text = r.summary().join("\n");
    assert!(r.singular_peak, "{text}");
    assert!(text.contains("sharp inside edge") && text.contains("fillet"), "{text}");
    // the peak is at the inside corner line x = y = 5
    let at = r.max_von_mises.at;
    assert!((at[0] - 5.0).abs() < 1.0 && (at[1] - 5.0).abs() < 1.0, "{at:?}");
    // and a finite peak away from it is reported, lower than the corner value
    let away = r.max_von_mises_away_from_sharp_edges.unwrap();
    assert!(away.value < r.max_von_mises.value);
}

/// The answer is a function of the problem only: a budget too short for the run refuses it
/// (`OutOfTime`), never answers with a coarser or partly solved mesh (under machine load that
/// once moved a safety factor from 654 to 9.6). Budgets from far too short to ample, each
/// either the same figures, bit for bit, or a refusal.
#[test]
fn a_short_budget_refuses_or_gives_the_same_answer() {
    let opts = |budget| FeaOptions { budget, max_refinements: 4, initial_tets: 3000, ..Default::default() };
    let full = solve(&bracket(opts(Duration::from_secs(600)))).unwrap();
    assert!(full.stats.refinements >= 1, "{:?}", full.stats);
    let mut refused = 0;
    for ms in [1, 20, 80, 200, 500, 1000, 4000] {
        let r = solve(&bracket(opts(Duration::from_millis(ms))));
        eprintln!("{ms} ms: {}", r.as_ref().map(|r| format!("{} MPa, {} tets", r.max_von_mises.value, r.stats.tets)).unwrap_or_else(|e| e.to_string()));
        match r {
            Ok(r) => {
                assert_eq!(r.max_von_mises.value.to_bits(), full.max_von_mises.value.to_bits(), "{ms} ms: {:?} vs {:?}", r.max_von_mises, full.max_von_mises);
                assert_eq!(r.max_displacement.value.to_bits(), full.max_displacement.value.to_bits(), "{ms} ms");
                assert_eq!((r.stats.tets, r.stats.refinements), (full.stats.tets, full.stats.refinements), "{ms} ms");
                assert_eq!(r.notes, full.notes, "{ms} ms");
            }
            Err(e) => {
                assert!(matches!(e, FeaError::OutOfTime { .. } | FeaError::Mesh(ploceus_sim::tetmesh::MeshError::Budget { .. })), "{ms} ms: {e:?}");
                if let FeaError::OutOfTime { .. } = e {
                    assert!(e.to_string().contains("did not finish within its budget"), "{e}");
                }
                refused += 1;
            }
        }
    }
    // A fast machine does this one within the second that even the shortest budget gets; nothing
    // does this one.
    let r = solve(&bracket(FeaOptions { initial_tets: 150_000, ..opts(Duration::from_millis(1)) }));
    assert!(refused >= 1 || matches!(r, Err(FeaError::OutOfTime { .. } | FeaError::Mesh(ploceus_sim::tetmesh::MeshError::Budget { .. }))), "{:?}", r.map(|r| r.stats));
}
