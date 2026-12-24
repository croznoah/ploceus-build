//! Heat as a load: growth held back, let go, and bent by a difference through the part.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{P3, box_surface};
use std::sync::Arc;
use std::time::Duration;

const E: f64 = 2300.0;
const A: f64 = 68e-6;

fn at(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn slide(name: &str, triangles: Vec<u32>) -> Support {
    Support { name: name.into(), triangles, kind: SupportKind::Slide }
}

/// A bar of 60 x 10 x 5 mm, `temp` at each point, 1 as stiff as it is when cold times `soft`.
fn bar(supports: impl Fn(&[P3], &[[u32; 3]]) -> Vec<Support>, temp: impl Fn(P3) -> f64 + Send + Sync + 'static, soft: f64) -> FeaResult {
    let (v, t) = box_surface([0.0; 3], [60.0, 10.0, 5.0]);
    let supports = supports(&v, &t);
    let warmth = Warmth { at: Arc::new(temp), from: 20.0, growth: A, stiff: Arc::new(move |_| soft) };
    solve(&FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(E, 0.35, 1240.0),
        supports,
        loads: vec![Load::Warmth(warmth)],
        options: FeaOptions { budget: Duration::from_secs(20), size: Some(2.5), adaptive: false, ..Default::default() },
    })
    .unwrap()
}

/// Held so that it can only not grow along x (`both`), or not even that.
fn ends(both: bool) -> impl Fn(&[P3], &[[u32; 3]]) -> Vec<Support> {
    move |v, t| {
        let mut s = vec![slide("x0", at(v, t, |q| q[0] == 0.0)), slide("y0", at(v, t, |q| q[1] == 0.0)), slide("z0", at(v, t, |q| q[2] == 0.0))];
        if both {
            s.push(slide("x1", at(v, t, |q| q[0] == 60.0)));
        }
        s
    }
}

#[test]
fn free_to_grow_it_is_not_stressed() {
    let r = bar(ends(false), |_| 60.0, 1.0);
    let grown = A * 40.0;
    let far = r.max_displacement;
    let e = grown * (60f64.powi(2) + 10f64.powi(2) + 5f64.powi(2)).sqrt();
    assert!((far.value / e - 1.0).abs() < 1e-4, "{} vs {e}", far.value);
    assert!(r.max_von_mises.value < 1e-3 * E * grown, "{}", r.max_von_mises.value);
}

#[test]
fn held_back_it_is_pressed() {
    for soft in [1.0, 0.4] {
        let r = bar(ends(true), |_| 60.0, soft);
        let e = E * A * 40.0 * soft;
        assert!((r.max_von_mises.value / e - 1.0).abs() < 1e-3, "{} vs {e}", r.max_von_mises.value);
        assert!((r.stress[0][0] / -e - 1.0).abs() < 1e-3);
        let push = r.reactions.iter().find(|r| r.support == "x1").unwrap().force[0];
        assert!((push / (-e * 50.0) - 1.0).abs() < 1e-3, "{push}");
        assert!(r.imbalance() < 1e-3);
    }
}

#[test]
fn warmer_on_top_it_bends_down_unstressed() {
    let r = bar(|v, t| vec![Support::fixed("wall", at(v, t, |q| q[0] == 0.0))], |p| 20.0 + 8.0 * p[2], 1.0);
    // Bent to a circle of 1/(A dT/h): its end goes down by L^2/2 of that.
    let e = A * 8.0 * 60f64.powi(2) / 2.0;
    let tip = r.mesh.nodes.iter().zip(&r.displacement).filter(|(p, _)| p[0] > 59.9 && p[2] < 0.1).map(|(_, u)| u[2]).fold(0.0, f64::min);
    // (And a little more: the wall holds its root from growing.)
    assert!((1.0..1.06).contains(&(tip / -e)), "{tip} vs {e}");
    let middle = r.mesh.nodes.iter().zip(&r.von_mises).filter(|(p, _)| p[0] > 25.0).map(|(_, s)| *s).fold(0.0, f64::max);
    assert!(middle < 0.02 * E * A * 40.0, "{middle}");
}
